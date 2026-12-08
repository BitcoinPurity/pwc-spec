//! The loopback relay of PWC-TRANSPORT-REMOTE-001 v0.2.0 §5.7: a relay on `127.0.0.1` for REMOTE Clients on the
//! same computer, such as a browser extension. It forwards events of kind 27180 to the subscriptions open at that
//! moment and stores nothing. It checks the shape of events, not their ids and signatures, which the recipients
//! check (REMOTE §5.4).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Map, Value};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch, OwnedSemaphorePermit, Semaphore};
use tokio::task::{JoinHandle, JoinSet};
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::StatusCode;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message;

/// The event kind of REMOTE.
const KIND: u64 = 27180;
/// The relay messages queued for one connection. A connection that does not take them misses events.
const OUTPUT: usize = 256;

/// The port and the limits of a loopback relay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopbackConfig {
    /// 0 for any free port.
    pub port: u16,
    /// More connections are refused at the handshake with HTTP 503.
    pub max_connections: usize,
    /// More subscriptions on one connection are refused with `CLOSED`.
    pub max_subscriptions: usize,
    /// A larger message closes its connection.
    pub max_message_bytes: usize,
}

impl Default for LoopbackConfig {
    fn default() -> Self {
        LoopbackConfig {
            port: 27180,
            max_connections: 128,
            max_subscriptions: 8,
            max_message_bytes: 262_144,
        }
    }
}

/// A loopback relay serving in the background. Dropping it, or `close`, stops it and closes its connections.
pub struct LoopbackRelay {
    url: String,
    stop: watch::Sender<bool>,
    task: Option<JoinHandle<()>>,
}

impl LoopbackRelay {
    /// Binds `127.0.0.1:<port>` and serves, inside a Tokio runtime. Fails when the port is taken.
    pub async fn start(config: LoopbackConfig) -> std::io::Result<LoopbackRelay> {
        let listener = TcpListener::bind(("127.0.0.1", config.port)).await?;
        let url = format!("ws://{}", listener.local_addr()?);
        let (stop, stopped) = watch::channel(false);
        let task = tokio::spawn(serve(listener, config, stopped));
        Ok(LoopbackRelay {
            url,
            stop,
            task: Some(task),
        })
    }

    /// `ws://127.0.0.1:<port>`.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Stops the relay and waits until its connections are closed.
    pub async fn close(mut self) {
        let _ = self.stop.send(true);
        if let Some(task) = self.task.take() {
            let _ = task.await;
        }
    }
}

impl Drop for LoopbackRelay {
    fn drop(&mut self) {
        let _ = self.stop.send(true);
    }
}

struct Relay {
    config: LoopbackConfig,
    slots: Arc<Semaphore>,
    connections: Mutex<HashMap<u64, Connection>>,
    next_id: AtomicU64,
}

struct Connection {
    out: mpsc::Sender<Message>,
    subscriptions: HashMap<String, Vec<Map<String, Value>>>,
}

async fn serve(listener: TcpListener, config: LoopbackConfig, stopped: watch::Receiver<bool>) {
    let relay = Arc::new(Relay {
        slots: Arc::new(Semaphore::new(config.max_connections)),
        config,
        connections: Mutex::new(HashMap::new()),
        next_id: AtomicU64::new(0),
    });
    let mut stop = stopped.clone();
    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                if let Ok((stream, _)) = accepted {
                    connections.spawn(serve_connection(relay.clone(), stream, stopped.clone()));
                }
            }
            Some(_) = connections.join_next(), if !connections.is_empty() => {}
            _ = stopping(&mut stop) => break,
        }
    }
    drop(listener);
    while connections.join_next().await.is_some() {}
}

async fn stopping(stopped: &mut watch::Receiver<bool>) {
    let _ = stopped.wait_for(|s| *s).await;
}

/// Whether a handshake comes from a web page: an `Origin` that is `null` or of scheme `http` or `https`.
fn from_web_page(request: &Request) -> bool {
    request
        .headers()
        .get_all("origin")
        .iter()
        .any(|origin| match origin.to_str() {
            Ok(o) => {
                let o = o.trim().to_ascii_lowercase();
                o == "null" || o.starts_with("http://") || o.starts_with("https://")
            }
            Err(_) => true,
        })
}

fn refusal(status: StatusCode) -> ErrorResponse {
    let mut response = ErrorResponse::new(None);
    *response.status_mut() = status;
    response
}

async fn serve_connection(relay: Arc<Relay>, stream: TcpStream, mut stopped: watch::Receiver<bool>) {
    let mut slot: Option<OwnedSemaphorePermit> = None;
    let check = |request: &Request, response: Response| {
        if from_web_page(request) {
            return Err(refusal(StatusCode::FORBIDDEN));
        }
        slot = relay.slots.clone().try_acquire_owned().ok();
        match slot {
            Some(_) => Ok(response),
            None => Err(refusal(StatusCode::SERVICE_UNAVAILABLE)),
        }
    };
    let limit = Some(relay.config.max_message_bytes);
    let config = WebSocketConfig::default().max_message_size(limit).max_frame_size(limit);
    let ws = tokio::select! {
        ws = tokio_tungstenite::accept_hdr_async_with_config(stream, check, Some(config)) => match ws {
            Ok(ws) => ws,
            Err(_) => return,
        },
        _ = stopping(&mut stopped) => return,
    };
    let id = relay.next_id.fetch_add(1, Ordering::Relaxed);
    let (out, mut queued) = mpsc::channel(OUTPUT);
    let connection = Connection {
        out: out.clone(),
        subscriptions: HashMap::new(),
    };
    relay.connections.lock().unwrap().insert(id, connection);
    let (mut sink, mut source) = ws.split();
    loop {
        tokio::select! {
            m = source.next() => match m {
                Some(Ok(Message::Text(t))) => relay.handle(id, &out, t.as_str()),
                Some(Ok(Message::Binary(_))) => notice(&out, "invalid: a relay message is text"),
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                Some(Ok(_)) => {}
            },
            Some(m) = queued.recv() => {
                if sink.send(m).await.is_err() {
                    break;
                }
            }
            _ = stopping(&mut stopped) => {
                let _ = sink.send(Message::Close(None)).await;
                break;
            }
        }
    }
    relay.connections.lock().unwrap().remove(&id);
    drop(slot);
}

fn text(message: Value) -> Message {
    Message::Text(message.to_string().into())
}

fn notice(out: &mpsc::Sender<Message>, message: &str) {
    let _ = out.try_send(text(json!(["NOTICE", message])));
}

impl Relay {
    fn handle(&self, connection: u64, out: &mpsc::Sender<Message>, message: &str) {
        let Ok(Value::Array(m)) = serde_json::from_str::<Value>(message) else {
            return notice(out, "invalid: a relay message is a JSON array");
        };
        match m.first().and_then(Value::as_str) {
            Some("EVENT") => self.publish(out, m.get(1)),
            Some("REQ") => self.subscribe(connection, out, &m),
            Some("CLOSE") => match m.get(1).and_then(Value::as_str) {
                Some(sub) => {
                    let mut connections = self.connections.lock().unwrap();
                    if let Some(c) = connections.get_mut(&connection) {
                        c.subscriptions.remove(sub);
                    }
                }
                None => notice(out, "invalid: CLOSE names a subscription"),
            },
            _ => notice(out, "unsupported: this relay takes EVENT, REQ and CLOSE"),
        }
    }

    /// Answers `OK` and sends an accepted event to the matching subscriptions open now; then forgets it.
    fn publish(&self, out: &mpsc::Sender<Message>, event: Option<&Value>) {
        let Some((event, id)) = event.and_then(|e| Some((e, e.get("id")?.as_str()?))) else {
            return notice(out, "invalid: an event has an id");
        };
        let refuse = |reason: &str| {
            let _ = out.try_send(text(json!(["OK", id, false, reason])));
        };
        if !nip01_shape(event) {
            return refuse("invalid: the event is not of the NIP-01 shape");
        }
        if event["kind"].as_u64() != Some(KIND) {
            return refuse("invalid: this relay takes only events of kind 27180");
        }
        let _ = out.try_send(text(json!(["OK", id, true, ""])));
        let connections = self.connections.lock().unwrap();
        for c in connections.values() {
            for (sub, filters) in &c.subscriptions {
                if filters.iter().any(|f| matches(f, event)) {
                    let _ = c.out.try_send(text(json!(["EVENT", sub, event])));
                }
            }
        }
    }

    fn subscribe(&self, connection: u64, out: &mpsc::Sender<Message>, m: &[Value]) {
        let Some(sub) = m
            .get(1)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty() && s.len() <= 64)
        else {
            return notice(out, "invalid: REQ names a subscription of 1 to 64 characters");
        };
        let closed = |reason: &str| {
            let _ = out.try_send(text(json!(["CLOSED", sub, reason])));
        };
        let filters: Option<Vec<Map<String, Value>>> = m[2..]
            .iter()
            .map(|f| f.as_object().filter(|f| usable(f)).cloned())
            .collect();
        let Some(filters) = filters.filter(|f| !f.is_empty()) else {
            return closed("unsupported: each filter names kind 27180 and at least one #p key");
        };
        let mut connections = self.connections.lock().unwrap();
        let Some(c) = connections.get_mut(&connection) else {
            return;
        };
        if !c.subscriptions.contains_key(sub) && c.subscriptions.len() >= self.config.max_subscriptions {
            return closed("error: too many subscriptions on this connection");
        }
        c.subscriptions.insert(sub.to_string(), filters);
        let _ = out.try_send(text(json!(["EOSE", sub])));
    }
}

/// A filter that names kind 27180 and at least one `#p` key (REMOTE §5.7).
fn usable(filter: &Map<String, Value>) -> bool {
    let kinds = filter.get("kinds").and_then(Value::as_array);
    let keys = filter.get("#p").and_then(Value::as_array);
    kinds.is_some_and(|k| k.contains(&json!(KIND)))
        && keys.is_some_and(|p| !p.is_empty() && p.iter().all(Value::is_string))
}

fn is_hex(v: Option<&Value>, len: usize) -> bool {
    v.and_then(Value::as_str)
        .is_some_and(|s| s.len() == len && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

/// The members of an event and their types (NIP-01).
fn nip01_shape(event: &Value) -> bool {
    let Some(e) = event.as_object() else {
        return false;
    };
    let tag = |t: &Value| {
        t.as_array()
            .is_some_and(|t| !t.is_empty() && t.iter().all(Value::is_string))
    };
    is_hex(e.get("id"), 64)
        && is_hex(e.get("pubkey"), 64)
        && is_hex(e.get("sig"), 128)
        && e.get("created_at").is_some_and(Value::is_u64)
        && e.get("kind").and_then(Value::as_u64).is_some_and(|k| k <= 65535)
        && e.get("content").is_some_and(Value::is_string)
        && e.get("tags")
            .and_then(Value::as_array)
            .is_some_and(|tags| tags.iter().all(tag))
}

/// NIP-01 filter matching; `limit` and unknown members do not narrow it.
fn matches(filter: &Map<String, Value>, event: &Value) -> bool {
    let listed = |list: &Value, v: &Value| list.as_array().is_some_and(|l| l.contains(v));
    let created_at = event["created_at"].as_u64();
    filter.iter().all(|(name, v)| match name.as_str() {
        "ids" => listed(v, &event["id"]),
        "authors" => listed(v, &event["pubkey"]),
        "kinds" => listed(v, &event["kind"]),
        "since" => v.as_u64().is_some_and(|since| created_at >= Some(since)),
        "until" => v.as_u64().is_some_and(|until| created_at <= Some(until)),
        _ => match name.strip_prefix('#') {
            Some(tag) if tag.len() == 1 => event["tags"]
                .as_array()
                .is_some_and(|tags| tags.iter().any(|t| t[0] == tag && listed(v, &t[1]))),
            _ => true,
        },
    })
}
