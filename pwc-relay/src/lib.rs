//! One WebSocket connection to a Nostr relay (NIP-01), kept open for one pairing: it publishes the pairing's
//! events and, on the receiving relays, subscribes for events to the pairing's transport key.

use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use nostr::event::{Event, EventBuilder, FinalizeEvent, Kind, Tag};
use nostr::key::{Keys, PublicKey};
use nostr::nips::nip42::ClientAuthentication;
use nostr::types::RelayUrl;
use serde_json::{json, Value};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, Notify};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{Error, Message};
use tokio_tungstenite::{Connector, MaybeTlsStream, WebSocketStream};

pub const KIND: u16 = 27180;
pub const MAX_RELAYS: usize = 8;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const FIRST_RETRY: Duration = Duration::from_secs(1);
const MAX_RETRY: Duration = Duration::from_secs(60);
const PING_INTERVAL: Duration = Duration::from_secs(30);
const SILENCE_LIMIT: Duration = Duration::from_secs(90);
/// How long a connection waits for the relay's answer to an event before it sends the next, and how long
/// one that is no longer used waits for the answers to what it sent.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(2);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(1);
/// After the relay refused an event as rate-limited, the connection sends nothing for this long, and for
/// twice as long when the relay refuses the event again. Sooner or more often makes it worse: relay.damus.io
/// accepts again only some 20 seconds after a refusal, and bans an address after three refusals in a row.
const FIRST_PAUSE: Duration = Duration::from_secs(30);
/// How often an event that the relay refused as rate-limited is sent again.
const RESENDS: u32 = 2;
/// An event sent later than this after it was signed is signed again: relays refuse ephemeral events that
/// are old, relay.damus.io those of about a minute.
const STALE: Duration = Duration::from_secs(30);
/// Larger than any event of this profile: NIP-44 carries at most 65,535 bytes of plaintext.
const MAX_RELAY_MESSAGE_BYTES: usize = 262_144;
/// The last events sent, kept until the relay answers them and to send again when it asks for authentication
/// first (NIP-42).
const KEPT_EVENTS: usize = 32;
/// Events that wait for a connection.
const QUEUE: usize = 256;

/// An event to publish.
pub struct Publish {
    /// The NIP-44 payload and the key it is for, from which the event is signed.
    pub content: String,
    pub recipient: PublicKey,
    pub signed: Signed,
    /// Client RPCs cease publication when their response deadline passes.
    pub deadline: Option<Instant>,
    /// Set once a relay of the pairing accepted the event.
    pub taken: Arc<AtomicBool>,
    /// Notified once the relay accepted the event (`OK` true).
    pub accepted: Option<Arc<Notify>>,
}

/// An event as it is sent.
#[derive(Clone)]
pub struct Signed {
    id: String,
    /// The `["EVENT", …]` message.
    text: String,
    at: Instant,
}

/// Signs an event of this profile with the current time.
pub fn sign(keys: &Keys, recipient: PublicKey, content: &str) -> Signed {
    let event = EventBuilder::new(Kind::Custom(KIND), content)
        .tag(Tag::public_key(recipient))
        .finalize(keys)
        .expect("the transport key signs");
    Signed {
        id: event.id.to_hex(),
        text: json!(["EVENT", event]).to_string(),
        at: Instant::now(),
    }
}

/// An event of a connection.
struct Sent {
    id: String,
    text: String,
    at: Instant,
    content: String,
    recipient: PublicKey,
    taken: Arc<AtomicBool>,
    accepted: Option<Arc<Notify>>,
    /// Whether the relay accepted or refused it; a request to authenticate first is not an answer.
    answered: bool,
    /// How often the relay refused it as rate-limited, and whether it waits to be sent.
    deadline: Option<Instant>,
    refusals: u32,
    waiting: bool,
}

fn tls() -> Arc<rustls::ClientConfig> {
    static CONFIG: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let mut roots = rustls::RootCertStore::empty();
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            let config = rustls::ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .expect("the ring provider supports the default TLS versions")
                .with_root_certificates(roots)
                .with_no_client_auth();
            Arc::new(config)
        })
        .clone()
}

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

async fn connect(url: &str) -> Result<Socket, Error> {
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_RELAY_MESSAGE_BYTES))
        .max_frame_size(Some(MAX_RELAY_MESSAGE_BYTES));
    let connector = Connector::Rustls(tls());
    let (socket, _) =
        tokio_tungstenite::connect_async_tls_with_config(url, Some(config), false, Some(connector)).await?;
    Ok(socket)
}

fn text(v: Value) -> Message {
    Message::Text(v.to_string().into())
}

/// Why a connection ended.
enum End {
    /// The pairing no longer uses this relay.
    Released,
    Lost,
}

/// Keeps a connection to `url` until `publish` is closed and empty. With `listening`, it subscribes for events
/// to `keys`: those the relay delivers go to `inbound` unverified, and `listening` is notified each time the
/// relay has the subscription.
pub async fn run(
    url: String,
    keys: Keys,
    listening: Option<Arc<Notify>>,
    mut publish: mpsc::Receiver<Publish>,
    inbound: mpsc::Sender<Event>,
) {
    let mut retry = FIRST_RETRY;
    loop {
        if let Ok(Ok(socket)) = tokio::time::timeout(CONNECT_TIMEOUT, connect(&url)).await {
            retry = FIRST_RETRY;
            if let End::Released = session(socket, &url, &keys, &listening, &mut publish, &inbound).await {
                return;
            }
        }
        if publish.is_closed() {
            return;
        }
        tokio::time::sleep(retry).await;
        retry = (retry * 2).min(MAX_RETRY);
    }
}

async fn session(
    socket: Socket,
    url: &str,
    keys: &Keys,
    listening: &Option<Arc<Notify>>,
    publish: &mut mpsc::Receiver<Publish>,
    inbound: &mpsc::Sender<Event>,
) -> End {
    let (mut sink, mut stream) = socket.split();
    let filter = json!({"kinds": [KIND], "#p": [keys.public_key().to_hex()]});
    let request = || text(json!(["REQ", "pwc", filter]));
    let subscribe = listening.is_some();
    if subscribe && sink.send(request()).await.is_err() {
        return End::Lost;
    }
    let mut authenticated = false;
    let mut kept: VecDeque<Sent> = VecDeque::new();
    // Set when the pairing stopped using this relay: until then the relay may answer what was sent.
    let mut released: Option<Instant> = None;
    // Events the relay refused before it was answered, and events already sent a second time.
    // One event at a time, so that a relay that limits writes refuses one event and not several: `awaited`
    // is the event sent last and how long its answer is waited for. After such a refusal nothing is sent
    // until `paused`.
    let mut paused: Option<Instant> = None;
    let mut awaited: Option<(String, Instant)> = None;
    let mut refused: Vec<String> = Vec::new();
    let mut repeated: HashSet<String> = HashSet::new();
    let mut ping = tokio::time::interval_at(Instant::now() + PING_INTERVAL, PING_INTERVAL);
    let mut heard = Instant::now();
    loop {
        if released.is_some_and(|until| kept.iter().all(|s| s.answered) || Instant::now() >= until) {
            let _ = sink.close().await;
            let _ = tokio::time::timeout(CLOSE_TIMEOUT, async { while stream.next().await.is_some() {} }).await;
            return End::Released;
        }
        // The oldest event that waits: after a pause those the relay refused as rate-limited go out first.
        if paused.is_none() && awaited.is_none() {
            if let Some(sent) = kept.iter_mut().find(|s| s.waiting) {
                sent.waiting = false;
                if sent.deadline.is_some_and(|t| Instant::now() >= t) {
                    sent.answered = true;
                    continue;
                }
                if sent.deadline.is_none() && sent.at.elapsed() > STALE {
                    // Signed again it has another id, and a Client that has it from another relay would
                    // take it for a new one.
                    if sent.taken.load(Ordering::Relaxed) {
                        sent.answered = true;
                        continue;
                    }
                    let signed = sign(keys, sent.recipient, &sent.content);
                    (sent.id, sent.text, sent.at) = (signed.id, signed.text, signed.at);
                }
                if sink.send(Message::Text(sent.text.clone().into())).await.is_err() {
                    return End::Lost;
                }
                awaited = Some((sent.id.clone(), Instant::now() + ANSWER_TIMEOUT));
            }
        }
        let holding = paused.is_some() || awaited.is_some();
        let again: Vec<String> = tokio::select! {
            p = publish.recv(), if released.is_none() && !holding => {
                let Some(p) = p else {
                    // A relay may drop what a connection sent just before it closed: wait for its answers.
                    released = Some(Instant::now() + ANSWER_TIMEOUT);
                    continue;
                };
                if kept.len() == KEPT_EVENTS {
                    kept.remove(kept.iter().position(|s| s.answered).unwrap_or(0));
                }
                kept.push_back(Sent {
                    id: p.signed.id,
                    text: p.signed.text,
                    at: p.signed.at,
                    content: p.content,
                    recipient: p.recipient,
                    taken: p.taken,
                    accepted: p.accepted,
                    answered: false,
                    deadline: p.deadline,
                    refusals: 0,
                    waiting: true,
                });
                continue;
            }
            _ = tokio::time::sleep_until(paused.unwrap_or_else(Instant::now)), if paused.is_some() => {
                paused = None;
                continue;
            }
            _ = tokio::time::sleep_until(awaited.as_ref().map_or_else(Instant::now, |a| a.1)), if awaited.is_some() => {
                awaited = None;
                continue;
            }
            _ = tokio::time::sleep_until(released.unwrap_or_else(Instant::now)), if released.is_some() => continue,
            m = stream.next() => {
                let Some(Ok(m)) = m else { return End::Lost };
                heard = Instant::now();
                let Message::Text(t) = m else { continue };
                let Ok(Value::Array(m)) = serde_json::from_str::<Value>(t.as_str()) else { continue };
                match (m.first().and_then(Value::as_str), m.as_slice()) {
                    (Some("EVENT"), [_, id, event]) if subscribe && id == "pwc" => {
                        if let Ok(event) = serde_json::from_value::<Event>(event.clone()) {
                            let _ = inbound.try_send(event);
                        }
                        continue;
                    }
                    (Some("EOSE"), [_, id]) if id == "pwc" => {
                        if let Some(listening) = listening {
                            listening.notify_one();
                        }
                        continue;
                    }
                    (Some("AUTH"), [_, Value::String(challenge)]) => {
                        let Ok(relay) = RelayUrl::parse(url) else { continue };
                        let Ok(auth) = ClientAuthentication::new(challenge.as_str(), relay).finalize(keys) else { continue };
                        if sink.send(text(json!(["AUTH", auth]))).await.is_err()
                            || (subscribe && sink.send(request()).await.is_err())
                        {
                            return End::Lost;
                        }
                        authenticated = true;
                        std::mem::take(&mut refused)
                    }
                    (Some("OK"), [_, Value::String(id), Value::Bool(false), Value::String(reason)])
                        if reason.starts_with("auth-required") =>
                    {
                        if authenticated {
                            vec![id.clone()]
                        } else {
                            refused.push(id.clone());
                            continue;
                        }
                    }
                    (Some("OK"), [_, Value::String(id), Value::Bool(false), Value::String(reason)])
                        if reason.starts_with("rate-limited")
                            && kept.iter().any(|s| s.id == *id && s.refusals < RESENDS) =>
                    {
                        awaited.take_if(|a| a.0 == *id);
                        for sent in kept.iter_mut().filter(|s| s.id == *id) {
                            paused = paused.max(Some(Instant::now() + FIRST_PAUSE * 2u32.pow(sent.refusals)));
                            sent.refusals += 1;
                            sent.waiting = true;
                        }
                        continue;
                    }
                    (Some("OK"), [_, Value::String(id), Value::Bool(accepted), ..]) => {
                        awaited.take_if(|a| a.0 == *id);
                        if let Some(sent) = kept.iter_mut().find(|s| s.id == *id) {
                            sent.answered = true;
                            if *accepted {
                                sent.taken.store(true, Ordering::Relaxed);
                            }
                            if let Some(waiting) = sent.accepted.take().filter(|_| *accepted) {
                                waiting.notify_one();
                            }
                        }
                        continue;
                    }
                    _ => continue,
                }
            }
            _ = ping.tick() => {
                if heard.elapsed() >= SILENCE_LIMIT || sink.send(Message::Ping(Vec::new().into())).await.is_err() {
                    return End::Lost;
                }
                continue;
            }
        };
        for id in again {
            let Some(sent) = kept.iter().find(|s| s.id == id) else {
                continue;
            };
            if sent.deadline.is_some_and(|t| Instant::now() >= t) {
                continue;
            }
            if repeated.insert(id) && sink.send(Message::Text(sent.text.clone().into())).await.is_err() {
                return End::Lost;
            }
        }
    }
}

/// The channel of a relay task.
pub fn channel() -> (mpsc::Sender<Publish>, mpsc::Receiver<Publish>) {
    mpsc::channel(QUEUE)
}

/// A relay list: 1 to `MAX_RELAYS` different `wss:` URLs. `ws:` is accepted for a loopback host only.
pub fn relay_list(relays: &[String]) -> Result<Vec<String>, String> {
    let mut list: Vec<String> = Vec::new();
    for r in relays {
        let usable = !r.contains(char::is_whitespace)
            && RelayUrl::parse(r).is_ok_and(|u| u.scheme().is_secure() || u.is_localhost());
        if !usable {
            return Err(format!("{r:?} is not a wss: URL"));
        }
        if !list.contains(r) {
            list.push(r.clone());
        }
    }
    if list.is_empty() || list.len() > MAX_RELAYS {
        return Err(format!("{} relays; 1 to {MAX_RELAYS} are accepted", list.len()));
    }
    Ok(list)
}

/// Six-digit SAS of REMOTE §4.4. The key order is always Client, then Provider.
pub fn sas(client: &[u8; 32], provider: &[u8; 32], secret: &[u8; 16]) -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::new()
        .chain_update(b"PWC-REMOTE-1 sas\0")
        .chain_update(client)
        .chain_update(provider)
        .chain_update(secret)
        .finalize();
    let prefix = u32::from_be_bytes(hash[..4].try_into().unwrap());
    format!("{:06}", prefix % 1_000_000)
}
