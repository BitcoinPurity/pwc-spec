//! Relays and a REMOTE Client for the tests (PWC-TRANSPORT-REMOTE-001 v0.2.0). The example program `remote_peer`
//! uses them too.
#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use futures_util::stream::SplitSink;
use futures_util::{SinkExt, StreamExt};
use nostr::event::{Event, EventBuilder, FinalizeEvent, Kind, Tag};
use nostr::key::{Keys, PublicKey};
use nostr::nips::nip42::ClientAuthentication;
use nostr::nips::nip44;
use nostr::types::{RelayUrl, Timestamp};
use pwc_loopback_relay::{LoopbackConfig, LoopbackRelay};
use serde_json::{json, Value};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{broadcast, mpsc};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

pub const WAIT: Duration = Duration::from_secs(5);
pub const KIND: u16 = 27180;

fn hex(bytes: &[u8]) -> String {
    bitcoin::hex::DisplayHex::to_lower_hex_string(bytes)
}

fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::getrandom(&mut b).unwrap();
    b
}

pub fn now() -> u64 {
    Timestamp::now().as_secs()
}

// ---------------------------------------------------------------------------------------------------------
// Relay

struct RelayState {
    events: broadcast::Sender<Value>,
    log: Mutex<Vec<Value>>,
    kill: broadcast::Sender<()>,
    mode: Mode,
    /// When a rate-limiting relay refused an event.
    refused: Mutex<Vec<tokio::time::Instant>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Recording,
    RequireAuth,
    Slow,
    Refusing,
    RateLimiting(Duration),
}

/// How long a slow relay takes to handle an event; a subscription takes it twice as long.
const SLOW: Duration = Duration::from_millis(300);

/// A relay on a loopback port: the loopback relay of `pwc-loopback-relay`, or a relay of the tests that records
/// what it accepted or misbehaves on purpose. None stores events for later subscriptions: each event goes to the
/// subscriptions that match it at that moment.
pub struct Relay {
    pub url: String,
    kind: RelayKind,
}

enum RelayKind {
    Loopback(LoopbackRelay),
    Test {
        state: Arc<RelayState>,
        task: JoinHandle<()>,
    },
}

impl Drop for Relay {
    fn drop(&mut self) {
        if let RelayKind::Test { state, task } = &self.kind {
            task.abort();
            let _ = state.kill.send(());
        }
    }
}

impl Relay {
    /// The loopback relay, on a free port.
    pub async fn start() -> Relay {
        let config = LoopbackConfig {
            port: 0,
            ..LoopbackConfig::default()
        };
        let relay = LoopbackRelay::start(config).await.unwrap();
        Relay {
            url: relay.url().to_string(),
            kind: RelayKind::Loopback(relay),
        }
    }

    /// A relay that keeps every event it accepted, for `events`, and whose connections `drop_connections` closes.
    pub async fn recording() -> Relay {
        Self::run(Mode::Recording).await
    }

    /// A relay that handles each event and subscription some time after it arrived, and not at all if the
    /// connection it came on has closed by then, as relays that queue their input do.
    pub async fn slow() -> Relay {
        Self::run(Mode::Slow).await
    }

    /// A relay that accepts no event: it answers each with `OK` false.
    pub async fn refusing() -> Relay {
        Self::run(Mode::Refusing).await
    }

    /// A relay that requires NIP-42 authentication: events only from an authenticated key, and subscriptions
    /// only for authenticated `#p` keys.
    pub async fn with_auth() -> Relay {
        Self::run(Mode::RequireAuth).await
    }

    /// A relay that accepts one event and refuses the next as rate-limited, and with it every event of the
    /// `period` that follows. It answers an event after 200 ms, and refuses an event older than 20 seconds.
    pub async fn rate_limiting(period: Duration) -> Relay {
        Self::run(Mode::RateLimiting(period)).await
    }

    async fn run(mode: Mode) -> Relay {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let state = Arc::new(RelayState {
            events: broadcast::channel(1024).0,
            log: Mutex::new(Vec::new()),
            kill: broadcast::channel(4).0,
            mode,
            refused: Mutex::new(Vec::new()),
        });
        let task = tokio::spawn({
            let (state, url) = (state.clone(), url.clone());
            async move {
                while let Ok((stream, _)) = listener.accept().await {
                    tokio::spawn(relay_connection(state.clone(), url.clone(), stream));
                }
            }
        });
        Relay {
            url,
            kind: RelayKind::Test { state, task },
        }
    }

    fn state(&self) -> &RelayState {
        match &self.kind {
            RelayKind::Test { state, .. } => state,
            RelayKind::Loopback(_) => panic!("the loopback relay keeps nothing; use Relay::recording()"),
        }
    }

    /// Every event the relay accepted, in order.
    pub fn events(&self) -> Vec<Value> {
        self.state().log.lock().unwrap().clone()
    }

    /// How many events a rate-limiting relay refused.
    pub fn refusals(&self) -> usize {
        self.state().refused.lock().unwrap().len()
    }

    /// Closes every open connection; the relay keeps accepting new ones.
    pub fn drop_connections(&self) {
        let _ = self.state().kill.send(());
    }
}

fn matches(filter: &Value, event: &Value) -> bool {
    let kind_ok = filter["kinds"].as_array().is_none_or(|k| k.contains(&event["kind"]));
    let p_ok = filter["#p"].as_array().is_none_or(|keys| {
        event["tags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t[0] == "p" && keys.contains(&t[1]))
    });
    kind_ok && p_ok
}

async fn relay_connection(state: Arc<RelayState>, url: String, stream: TcpStream) {
    let Ok(ws) = tokio_tungstenite::accept_async(stream).await else {
        return;
    };
    let (mut sink, mut stream) = ws.split();
    let mut events = state.events.subscribe();
    let mut kill = state.kill.subscribe();
    let mut subs: HashMap<String, Value> = HashMap::new();
    let mut authed: HashSet<String> = HashSet::new();
    let challenge = hex(&random::<16>());
    let require_auth = state.mode == Mode::RequireAuth;
    if require_auth {
        let _ = sink.send(text(json!(["AUTH", challenge]))).await;
    }
    let accept = |e: &Value| {
        state.log.lock().unwrap().push(e.clone());
        let _ = state.events.send(e.clone());
        json!(["OK", e["id"], true, ""])
    };
    // The messages a slow relay has not handled yet.
    let mut queued: Vec<(tokio::time::Instant, Value)> = Vec::new();
    loop {
        let due = queued.iter().map(|(at, _)| *at).min();
        let reply = tokio::select! {
            _ = tokio::time::sleep_until(due.unwrap_or_else(tokio::time::Instant::now)), if due.is_some() => {
                let first = queued.iter().position(|(at, _)| Some(*at) == due).unwrap();
                let (_, m) = queued.remove(first);
                if m[0] == "EVENT" {
                    vec![accept(&m[1])]
                } else {
                    subs.insert(m[1].as_str().unwrap().into(), m[2].clone());
                    vec![json!(["EOSE", m[1]])]
                }
            }
            m = stream.next() => {
                let Some(Ok(m)) = m else { break };
                let Message::Text(t) = m else { continue };
                let m: Value = serde_json::from_str(t.as_str()).unwrap();
                match m[0].as_str().unwrap() {
                    "EVENT" => {
                        let e = &m[1];
                        if require_auth && !authed.contains(e["pubkey"].as_str().unwrap()) {
                            vec![json!(["OK", e["id"], false, "auth-required: authenticate to publish"])]
                        } else if state.mode == Mode::Refusing {
                            vec![json!(["OK", e["id"], false, "blocked: this relay takes no events"])]
                        } else if state.mode == Mode::Slow {
                            queued.push((tokio::time::Instant::now() + SLOW, m.clone()));
                            vec![]
                        } else if matches!(state.mode, Mode::RateLimiting(_))
                            && e["created_at"].as_u64().unwrap() + 20 < now()
                        {
                            state.refused.lock().unwrap().push(tokio::time::Instant::now());
                            vec![json!(["OK", e["id"], false, "invalid: ephemeral event expired"])]
                        } else if matches!(state.mode, Mode::RateLimiting(period) if {
                            // The answer of a relay elsewhere takes time.
                            tokio::time::sleep(Duration::from_millis(200)).await;
                            let mut refused = state.refused.lock().unwrap();
                            let limited = !state.log.lock().unwrap().is_empty()
                                && refused.first().is_none_or(|first| first.elapsed() < period);
                            if limited {
                                refused.push(tokio::time::Instant::now());
                            }
                            limited
                        }) {
                            vec![json!(["OK", e["id"], false, "rate-limited: slow down"])]
                        } else {
                            vec![accept(e)]
                        }
                    }
                    "REQ" => {
                        let allowed = !require_auth
                            || m[2]["#p"].as_array().is_some_and(|k| k.iter().all(|k| authed.contains(k.as_str().unwrap())));
                        if state.mode == Mode::Slow {
                            queued.push((tokio::time::Instant::now() + 2 * SLOW, m.clone()));
                            vec![]
                        } else if allowed {
                            subs.insert(m[1].as_str().unwrap().into(), m[2].clone());
                            vec![json!(["EOSE", m[1]])]
                        } else {
                            vec![json!(["CLOSED", m[1], "auth-required: authenticate to subscribe"])]
                        }
                    }
                    "CLOSE" => {
                        subs.remove(m[1].as_str().unwrap());
                        vec![]
                    }
                    "AUTH" => {
                        let e = Event::from_json(m[1].to_string()).unwrap();
                        let tag = |name: &str| e.tags.iter().find(|t| t.kind() == name).and_then(|t| t.content().map(str::to_string));
                        let ok = e.verify().is_ok()
                            && e.kind == Kind::Authentication
                            && tag("challenge").as_deref() == Some(challenge.as_str())
                            && tag("relay").is_some_and(|r| r.trim_end_matches('/') == url);
                        if ok {
                            authed.insert(e.pubkey.to_hex());
                        }
                        vec![json!(["OK", m[1]["id"], ok, ""])]
                    }
                    _ => vec![],
                }
            }
            e = events.recv() => {
                let Ok(e) = e else { break };
                subs.iter().filter(|(_, f)| matches(f, &e)).map(|(id, _)| json!(["EVENT", id, e])).collect()
            }
            _ = kill.recv() => break,
        };
        for r in reply {
            if sink.send(text(r)).await.is_err() {
                return;
            }
        }
    }
}

async fn next_json<S: StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin>(
    stream: &mut S,
) -> Value {
    match stream.next().await.unwrap().unwrap() {
        Message::Text(t) => serde_json::from_str(t.as_str()).unwrap(),
        m => panic!("unexpected {m:?}"),
    }
}

fn text(v: Value) -> Message {
    Message::Text(v.to_string().into())
}

// ---------------------------------------------------------------------------------------------------------
// Client

type Sink = SplitSink<WebSocketStream<MaybeTlsStream<TcpStream>>, Message>;

/// The Client side of REMOTE, as far as the Provider tests need it.
pub struct RemoteClient {
    pub keys: Keys,
    pub secret: [u8; 16],
    pub name: String,
    /// The relays the Client listens on.
    pub relays: Vec<String>,
    pub provider_key: Option<PublicKey>,
    pub provider_relays: Vec<String>,
    conns: HashMap<String, Sink>,
    inbox: mpsc::UnboundedReceiver<Value>,
    inbox_tx: mpsc::UnboundedSender<Value>,
    seen: HashSet<String>,
    parts: HashMap<String, BTreeMap<u64, Vec<u8>>>,
    /// The number of events that carried the last message `recv` returned.
    pub last_parts: usize,
    next_id: u64,
    /// `pwc.event` notifications received while waiting for a response.
    pub events: Vec<Value>,
    /// The parameters of `remote.delegatedEvent` notifications received while waiting for a response.
    pub delegated_events: Vec<Value>,
    /// Whether the pairing URI asks for delegator pairing (REMOTE §4.6).
    pub delegator: bool,
    /// Whether the Client answers the NIP-42 challenge a relay sends when a connection opens.
    auth: bool,
}

impl RemoteClient {
    pub async fn new(relays: &[&Relay]) -> RemoteClient {
        Self::build(relays, false).await
    }

    /// A Client for relays that require NIP-42 authentication.
    pub async fn authenticating(relays: &[&Relay]) -> RemoteClient {
        Self::build(relays, true).await
    }

    async fn build(relays: &[&Relay], auth: bool) -> RemoteClient {
        let (inbox_tx, inbox) = mpsc::unbounded_channel();
        let mut c = RemoteClient {
            keys: Keys::generate(),
            secret: random(),
            name: "Remote test client".into(),
            relays: relays.iter().map(|r| r.url.clone()).collect(),
            provider_key: None,
            provider_relays: Vec::new(),
            conns: HashMap::new(),
            inbox,
            inbox_tx,
            seen: HashSet::new(),
            parts: HashMap::new(),
            last_parts: 0,
            next_id: 1,
            events: Vec::new(),
            delegated_events: Vec::new(),
            delegator: false,
            auth,
        };
        c.reconnect().await;
        c
    }

    /// Opens new connections to the Client's relays and subscribes on them; other connections are opened
    /// again when next used.
    pub async fn reconnect(&mut self) {
        self.conns.clear();
        for url in self.relays.clone() {
            self.listen(&url).await;
        }
    }

    /// Subscribes on `url` for events to the Client's key.
    pub async fn listen(&mut self, url: &str) {
        let filter = json!({"kinds": [KIND], "#p": [self.keys.public_key().to_hex()]});
        self.send_to(url, json!(["REQ", "client", filter])).await;
    }

    async fn send_to(&mut self, url: &str, message: Value) {
        if !self.conns.contains_key(url) {
            let (ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();
            let (mut sink, mut stream) = ws.split();
            if self.auth {
                let challenge = next_json(&mut stream).await;
                assert_eq!(challenge[0], "AUTH");
                let auth = ClientAuthentication::new(challenge[1].as_str().unwrap(), RelayUrl::parse(url).unwrap())
                    .finalize(&self.keys)
                    .unwrap();
                sink.send(text(json!(["AUTH", auth]))).await.unwrap();
                let ok = next_json(&mut stream).await;
                assert_eq!((&ok[0], &ok[2]), (&json!("OK"), &json!(true)), "{ok}");
            }
            let inbox = self.inbox_tx.clone();
            tokio::spawn(async move {
                while let Some(Ok(m)) = stream.next().await {
                    let Message::Text(t) = m else { continue };
                    let m: Value = serde_json::from_str(t.as_str()).unwrap();
                    if m[0] == "EVENT" && inbox.send(m[2].clone()).is_err() {
                        return;
                    }
                }
            });
            self.conns.insert(url.to_string(), sink);
        }
        let _ = self.conns.get_mut(url).unwrap().send(text(message)).await;
    }

    pub fn uri(&self) -> String {
        let encode = |s: &str| {
            s.bytes()
                .map(|b| match b {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
                    _ => format!("%{b:02X}"),
                })
                .collect::<String>()
        };
        let relays: String = self.relays.iter().map(|r| format!("&relay={}", encode(r))).collect();
        format!(
            "pwc-remote://{}?v=1&secret={}{relays}&name={}{}",
            self.keys.public_key().to_hex(),
            hex(&self.secret),
            encode(&self.name),
            if self.delegator { "&delegator=1" } else { "" }
        )
    }

    /// The SAS of REMOTE §4.4 for this pairing.
    pub fn sas(&self) -> String {
        pwc_provider::remote::sas(
            self.keys.public_key().as_bytes(),
            self.provider_key.expect("paired").as_bytes(),
            &self.secret,
        )
    }

    /// An event of this profile from `keys` to `recipient` with `plaintext`, created at `created_at`.
    pub fn event_from(keys: &Keys, recipient: &PublicKey, plaintext: &str, created_at: u64) -> Event {
        let content = nip44::encrypt(keys.secret_key(), recipient, plaintext, nip44::Version::V2).unwrap();
        EventBuilder::new(Kind::Custom(KIND), content)
            .tag(Tag::public_key(*recipient))
            .custom_created_at(Timestamp::from(created_at))
            .finalize(keys)
            .unwrap()
    }

    /// An event from the Client to the Provider.
    pub fn event(&self, plaintext: &str) -> Event {
        Self::event_from(&self.keys, &self.provider_key.expect("paired"), plaintext, now())
    }

    /// Publishes an event, given as JSON, to every relay of the Provider.
    pub async fn publish(&mut self, event: &Value) {
        for url in self.provider_relays.clone() {
            self.send_to(&url, json!(["EVENT", event])).await;
        }
    }

    /// Sends a whole message, split under REMOTE §5.6 when it is large.
    pub async fn send_plain(&mut self, plaintext: &str) {
        let parts = self.split(plaintext);
        for p in parts {
            let e = self.event(&p);
            self.publish(&serde_json::to_value(&e).unwrap()).await;
        }
    }

    /// The plaintexts that carry `plaintext`: itself, or its parts.
    pub fn split(&self, plaintext: &str) -> Vec<String> {
        let bytes = plaintext.as_bytes();
        if bytes.len() <= 8192 {
            return vec![plaintext.to_string()];
        }
        let message_id = hex(&random::<16>());
        let slices: Vec<&[u8]> = bytes.chunks(6000).collect();
        slices
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let data = base64::engine::general_purpose::STANDARD.encode(s);
                json!({"pwc_part": {"message_id": message_id, "index": i, "count": slices.len(), "data": data}})
                    .to_string()
            })
            .collect()
    }

    /// The next event addressed to the Client that it has not seen yet, or `None` after `wait`.
    async fn next_raw(&mut self, wait: Duration) -> Option<Event> {
        let deadline = tokio::time::Instant::now() + wait;
        loop {
            let v = tokio::time::timeout_at(deadline, self.inbox.recv()).await.ok()??;
            if self.seen.insert(v["id"].as_str().unwrap().to_string()) {
                super::schema::remote("NostrEvent", &v).unwrap();
                let e = Event::from_json(v.to_string()).unwrap();
                e.verify().expect("the Provider's events verify");
                return Some(e);
            }
        }
    }

    /// The next whole message within `wait`, checked against the schema. Before pairing, the author of the
    /// first event is taken as the Provider.
    pub async fn recv_within(&mut self, wait: Duration) -> Option<Value> {
        let deadline = tokio::time::Instant::now() + wait;
        let mut count = 0;
        loop {
            let e = self
                .next_raw(deadline.saturating_duration_since(tokio::time::Instant::now()))
                .await?;
            if let Some(p) = self.provider_key {
                assert_eq!(e.pubkey, p, "an event from another key");
            }
            let plain = nip44::decrypt(self.keys.secret_key(), &e.pubkey, &e.content).expect("decrypts");
            let v: Value = serde_json::from_str(&plain).unwrap();
            count += 1;
            let whole = match v.get("pwc_part") {
                None => {
                    assert!(plain.len() <= 8192, "a message of {} bytes was not split", plain.len());
                    v
                }
                Some(p) => {
                    super::schema::remote("RemotePart", &v).unwrap();
                    let data = base64::engine::general_purpose::STANDARD
                        .decode(p["data"].as_str().unwrap())
                        .unwrap();
                    assert!(data.len() <= 6000);
                    let id = p["message_id"].as_str().unwrap().to_string();
                    let got = self.parts.entry(id.clone()).or_default();
                    got.insert(p["index"].as_u64().unwrap(), data);
                    if got.len() as u64 != p["count"].as_u64().unwrap() {
                        continue;
                    }
                    let bytes: Vec<u8> = self.parts.remove(&id).unwrap().into_values().flatten().collect();
                    assert!(bytes.len() > 8192, "a message of {} bytes was split", bytes.len());
                    serde_json::from_slice(&bytes).unwrap()
                }
            };
            check_plaintext(&whole);
            self.last_parts = count;
            return Some(whole);
        }
    }

    pub async fn recv(&mut self) -> Value {
        self.recv_within(WAIT).await.expect("a message in time")
    }

    /// Fails if a message arrives within a short time.
    pub async fn no_message(&mut self) {
        let got = self.recv_within(Duration::from_millis(300)).await;
        assert!(got.is_none(), "unexpected message {}", got.unwrap());
    }

    /// Waits for `remote.paired`, pins the Provider's key and relays, and returns the parameters.
    pub async fn paired(&mut self) -> Value {
        self.paired_within(WAIT).await
    }

    /// `paired`, for a User who takes up to `wait` to answer the pairing prompt.
    pub async fn paired_within(&mut self, wait: Duration) -> Value {
        let e = self.next_raw(wait).await.expect("remote.paired in time");
        let plain = nip44::decrypt(self.keys.secret_key(), &e.pubkey, &e.content).unwrap();
        let v: Value = serde_json::from_str(&plain).unwrap();
        check_plaintext(&v);
        assert_eq!(v["method"], "remote.paired", "{v}");
        let p = v["params"].clone();
        assert_eq!(p["secret"], json!(hex(&self.secret)));
        self.provider_key = Some(e.pubkey);
        self.provider_relays = p["relays"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r.as_str().unwrap().to_string())
            .collect();
        p
    }

    pub async fn send_request(&mut self, method: &str, params: Value) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.send_plain(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string())
            .await;
        id
    }

    /// Keeps an event notification in `events` or `delegated_events`; false for any other message.
    fn keep_event(&mut self, v: &Value) -> bool {
        match v["method"].as_str() {
            Some("pwc.event") => self.events.push(v["params"].clone()),
            Some("remote.delegatedEvent") => self.delegated_events.push(v["params"].clone()),
            _ => return false,
        }
        true
    }

    /// Waits for the response with `id`, keeping event notifications.
    pub async fn response(&mut self, id: &Value) -> Value {
        loop {
            let v = self.recv().await;
            if self.keep_event(&v) {
                continue;
            }
            assert_eq!(&v["id"], id, "unexpected message {v}");
            return v;
        }
    }

    /// Sends a request and returns the response message.
    pub async fn call(&mut self, method: &str, params: Value) -> Value {
        let id = self.send_request(method, params).await;
        let v = self.response(&json!(id)).await;
        if let Some(r) = v.get("result") {
            if method.starts_with("remote.") {
                super::schema::remote(&format!("{method}.result"), r).unwrap();
            } else if super::schema::core_defines(&format!("{method}.result")) {
                super::schema::core(&format!("{method}.result"), r).unwrap();
            }
        }
        v
    }

    pub async fn request(&mut self, method: &str, params: Value) -> Result<Value, Value> {
        let v = self.call(method, params).await;
        match v.get("result") {
            Some(r) => Ok(r.clone()),
            None => Err(v["error"]["data"].clone()),
        }
    }

    pub async fn ok(&mut self, method: &str, params: Value) -> Value {
        match self.request(method, params).await {
            Ok(r) => r,
            Err(e) => panic!("{method} failed: {e}"),
        }
    }

    /// Sends a request that must fail; returns its error code.
    pub async fn fails(&mut self, method: &str, params: Value) -> String {
        match self.request(method, params).await {
            Ok(r) => panic!("{method} unexpectedly succeeded: {r}"),
            Err(e) => e["code"].as_str().unwrap().to_string(),
        }
    }

    /// The next event notification, from those already received or the next messages.
    pub async fn next_event(&mut self) -> Value {
        while self.events.is_empty() {
            let v = self.recv().await;
            self.keep_event(&v);
        }
        self.events.remove(0)
    }

    /// The parameters of the next `remote.delegatedEvent`, from those already received or the next messages.
    pub async fn next_delegated_event(&mut self) -> Value {
        while self.delegated_events.is_empty() {
            let v = self.recv().await;
            self.keep_event(&v);
        }
        self.delegated_events.remove(0)
    }

    /// `remote.openDelegate` for a web origin; returns the result.
    pub async fn open_delegate(&mut self, origin: &str, private: bool) -> Value {
        let principal = json!({"kind": "web_origin", "origin": origin, "private": private});
        self.ok("remote.openDelegate", json!({ "principal": principal })).await
    }

    /// A Core request of a delegated principal through `remote.delegated`; its result is checked against the
    /// Core schema.
    pub async fn delegated(&mut self, delegate_id: &Value, method: &str, params: Value) -> Result<Value, Value> {
        let outer = json!({"delegate_id": delegate_id, "method": method, "params": params});
        let r = self.request("remote.delegated", outer).await?;
        if super::schema::core_defines(&format!("{method}.result")) {
            super::schema::core(&format!("{method}.result"), &r).unwrap();
        }
        Ok(r)
    }

    pub async fn delegated_ok(&mut self, delegate_id: &Value, method: &str, params: Value) -> Value {
        match self.delegated(delegate_id, method, params).await {
            Ok(r) => r,
            Err(e) => panic!("{method} failed: {e}"),
        }
    }

    pub async fn delegated_fails(&mut self, delegate_id: &Value, method: &str, params: Value) -> String {
        match self.delegated(delegate_id, method, params).await {
            Ok(r) => panic!("{method} unexpectedly succeeded: {r}"),
            Err(e) => e["code"].as_str().unwrap().to_string(),
        }
    }

    /// Polls `operation.get` of a delegated principal until the Operation is terminal.
    pub async fn delegated_wait(&mut self, delegate_id: &Value, op_id: &str) -> Value {
        let deadline = tokio::time::Instant::now() + WAIT;
        loop {
            let op = self
                .delegated_ok(delegate_id, "operation.get", json!({"operation_id": op_id}))
                .await;
            let s = op["state"].as_str().unwrap();
            if ["completed", "rejected", "expired", "canceled", "failed"].contains(&s) {
                return op;
            }
            assert!(tokio::time::Instant::now() < deadline, "Operation {op_id} still {s}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// Polls `operation.get` until the Operation is terminal.
    pub async fn wait(&mut self, op_id: &str) -> Value {
        let deadline = tokio::time::Instant::now() + WAIT;
        loop {
            let op = self.ok("operation.get", json!({"operation_id": op_id})).await;
            let s = op["state"].as_str().unwrap();
            if ["completed", "rejected", "expired", "canceled", "failed"].contains(&s) {
                return op;
            }
            assert!(tokio::time::Instant::now() < deadline, "Operation {op_id} still {s}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

/// Validates a whole message of the Provider.
fn check_plaintext(v: &Value) {
    super::schema::remote("Plaintext", v).unwrap();
    match v["method"].as_str() {
        Some("pwc.event") => super::schema::core("PwcEvent", &v["params"]).unwrap(),
        Some("remote.delegatedEvent") => super::schema::core("PwcEvent", &v["params"]["event"]).unwrap(),
        _ => {}
    }
}
