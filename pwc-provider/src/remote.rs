//! PWC-TRANSPORT-REMOTE-001 v0.2.0, Provider side: Clients on other devices, reached through Nostr relays, and
//! the delegated principals of delegator pairings.

mod delegate;

use pwc_relay::{self as relay, relay_list};
pub use pwc_relay::{KIND, MAX_RELAYS};

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fmt;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};

use nostr::event::{Event, EventId, Kind};
use nostr::key::{Keys, PublicKey, SecretKey};
use nostr::nips::nip44;
use nostr::types::Timestamp;
use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::{mpsc, Notify};
use tokio::task::JoinSet;

use crate::error::{err, ErrorCode, PwcError};
use crate::local::{params, parse, response, rpc_error, EmptyParams, Parsed};
use crate::prompt::{RemotePairingRequest, RemotePeer};
use crate::provider::{Outbound, PairedClient, Provider, RemoteRecord};
use crate::types::{random_bytes, Base64, Hex, Id, Text};

/// `max_message_bytes` of `remote.paired`.
pub const MAX_MESSAGE_BYTES: usize = 1_048_576;
/// The most requests of one principal that may be unanswered: the pairing's own, or a delegated principal's.
pub const MAX_OUTSTANDING: usize = 16;
/// The most requests of one pairing that may be unanswered, its delegated principals included.
pub const MAX_PAIRING_OUTSTANDING: usize = 64;

const SPLIT_ABOVE: usize = 8192;
const PART_BYTES: usize = 6000;
const CLOCK_WINDOW_SECS: u64 = 300;
const ID_MEMORY: Duration = Duration::from_secs(600);
const PART_TIMEOUT: Duration = Duration::from_secs(120);
/// How long it may take until one relay of the Provider has the subscription and one relay of the Client has
/// accepted `remote.paired`.
const SEND_TIMEOUT: Duration = Duration::from_secs(10);
/// How long the connections of an ending pairing may take to send what is queued and close.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(4);

#[derive(Debug)]
pub enum RemoteError {
    /// A relay list of the host is not 1 to 8 `wss:` URLs.
    InvalidRelay(String),
    /// The pairing URI is not one of REMOTE §4.1.
    InvalidUri(String),
    /// The User refused the pairing.
    Refused,
    /// The pairing prompt was not answered in time.
    Expired,
    /// No relay of the Client took `remote.paired`.
    RelayUnavailable,
    /// The Client asked for delegator pairing, which `Config::delegation` does not allow.
    DelegationDisabled,
}

impl fmt::Display for RemoteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidRelay(m) => write!(f, "invalid relay list: {m}"),
            Self::InvalidUri(m) => write!(f, "invalid pairing URI: {m}"),
            Self::Refused => write!(f, "the pairing was refused"),
            Self::Expired => write!(f, "the pairing prompt was not answered in time"),
            Self::RelayUnavailable => write!(f, "no relay of the application could be reached"),
            Self::DelegationDisabled => write!(f, "the application asked to act on behalf of websites, which is off"),
        }
    }
}

impl std::error::Error for RemoteError {}

pub use pwc_relay::sas;

fn is_lower_hex(s: &str) -> bool {
    s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A pairing URI of REMOTE §4.1.
#[derive(Debug)]
struct PairingUri {
    client_key: PublicKey,
    secret: [u8; 16],
    relays: Vec<String>,
    name: Text,
    delegator: bool,
}

fn parse_uri(uri: &str) -> Result<PairingUri, String> {
    let rest = uri
        .strip_prefix("pwc-remote://")
        .ok_or("it does not start with pwc-remote://")?;
    let (key, query) = rest.split_once('?').ok_or("it has no parameters")?;
    let client_key = PublicKey::from_hex(key)
        .ok()
        .filter(|k| key.len() == 64 && is_lower_hex(key) && k.xonly().is_ok())
        .ok_or("the key is not a public key in 64 lowercase hex characters")?;
    let (mut version, mut secret, mut name, mut relays, mut delegator) = (None, None, None, Vec::new(), None);
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').ok_or("a parameter has no value")?;
        let v = percent_encoding::percent_decode_str(v)
            .decode_utf8()
            .map_err(|_| "a parameter is not UTF-8")?
            .into_owned();
        match k {
            "v" => version = Some(v),
            "secret" => secret = Some(v),
            "name" => name = Some(v),
            "relay" => relays.push(v),
            "delegator" => delegator = Some(v),
            _ => {}
        }
    }
    if version.as_deref() != Some("1") {
        return Err("v is not 1".into());
    }
    let secret = secret
        .filter(|s| is_lower_hex(s))
        .and_then(|s| <[u8; 16] as bitcoin::hex::FromHex>::from_hex(&s).ok())
        .ok_or("secret is not 32 lowercase hex characters")?;
    let name = name
        .and_then(|n| serde_json::from_value::<Text>(Value::String(n)).ok())
        .ok_or("name is not a display text")?;
    if delegator.as_deref().is_some_and(|d| d != "1") {
        return Err("delegator is not 1".into());
    }
    Ok(PairingUri {
        client_key,
        secret,
        relays: relay_list(&relays)?,
        name,
        delegator: delegator.is_some(),
    })
}

// ---------------------------------------------------------------------------------------------------------
// Large messages (REMOTE §5.6)

/// The plaintexts that carry `message`: itself, or its parts.
fn split(message: &[u8]) -> Vec<Vec<u8>> {
    if message.len() <= SPLIT_ABOVE {
        return vec![message.to_vec()];
    }
    let message_id = Hex(random_bytes::<16>().to_vec());
    let count = message.len().div_ceil(PART_BYTES);
    message
        .chunks(PART_BYTES)
        .enumerate()
        .map(|(index, slice)| {
            let part =
                json!({"message_id": message_id, "index": index, "count": count, "data": Base64(slice.to_vec())});
            serde_json::to_vec(&json!({ "pwc_part": part })).expect("JSON value serializes")
        })
        .collect()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PartEnvelope {
    pwc_part: Part,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Part {
    message_id: Hex,
    index: u32,
    count: u32,
    data: Base64,
}

struct Partial {
    count: u32,
    slices: BTreeMap<u32, Vec<u8>>,
    first: Instant,
}

/// The parts of the messages of one pairing that are not complete yet. Together they never hold more than
/// `limit` bytes.
struct Reassembly {
    limit: usize,
    held: usize,
    messages: HashMap<Vec<u8>, Partial>,
}

impl Reassembly {
    fn new(limit: usize) -> Self {
        Reassembly {
            limit,
            held: 0,
            messages: HashMap::new(),
        }
    }

    fn forget(&mut self, message_id: &[u8]) {
        if let Some(m) = self.messages.remove(message_id) {
            self.held -= m.slices.values().map(Vec::len).sum::<usize>();
        }
    }

    /// Takes a part that arrived at `now`; returns the message it completes.
    fn add(&mut self, part: Part, now: Instant) -> Option<Vec<u8>> {
        let late: Vec<Vec<u8>> = self
            .messages
            .iter()
            .filter(|(_, m)| now.duration_since(m.first) >= PART_TIMEOUT)
            .map(|(id, _)| id.clone())
            .collect();
        late.iter().for_each(|id| self.forget(id));
        let Part {
            message_id: Hex(id),
            index,
            count,
            data: Base64(data),
        } = part;
        if id.len() != 16 || count < 2 || index >= count {
            return None;
        }
        if self.held + data.len() > self.limit {
            self.forget(&id);
            return None;
        }
        let message = self.messages.entry(id.clone()).or_insert_with(|| Partial {
            count,
            slices: BTreeMap::new(),
            first: now,
        });
        if message.count != count || message.slices.contains_key(&index) {
            return None;
        }
        self.held += data.len();
        message.slices.insert(index, data);
        if message.slices.len() < count as usize {
            return None;
        }
        let whole = self.messages.remove(&id)?;
        let bytes: Vec<u8> = whole.slices.into_values().flatten().collect();
        self.held -= bytes.len();
        Some(bytes)
    }
}

/// The ids of the events accepted in the last 600 seconds (REMOTE §5.5).
#[derive(Default)]
struct Seen {
    order: VecDeque<(Instant, EventId)>,
    ids: HashSet<EventId>,
}

impl Seen {
    /// False if `id` was accepted before.
    fn insert(&mut self, id: EventId, now: Instant) -> bool {
        while let Some((t, old)) = self.order.front() {
            if now.duration_since(*t) < ID_MEMORY {
                break;
            }
            self.ids.remove(old);
            self.order.pop_front();
        }
        if !self.ids.insert(id) {
            return false;
        }
        self.order.push_back((now, id));
        true
    }
}

// ---------------------------------------------------------------------------------------------------------
// The relay connections of one pairing (REMOTE §5.1 to §5.3)

struct Links {
    keys: Keys,
    client_key: PublicKey,
    /// The Provider's relays of this pairing.
    listen: Vec<String>,
    /// The Client's relays.
    publish: Vec<String>,
    relays: HashMap<String, mpsc::Sender<relay::Publish>>,
    tasks: JoinSet<()>,
    inbound: mpsc::Sender<Event>,
    /// Notified when one of the Provider's relays has the subscription.
    listening: Arc<Notify>,
}

impl Links {
    /// Connects to the relays. The receiver gets the events the Provider's relays deliver, unverified.
    fn new(
        keys: Keys,
        client_key: PublicKey,
        listen: Vec<String>,
        publish: Vec<String>,
        buffer: usize,
    ) -> (Links, mpsc::Receiver<Event>) {
        let (inbound, events) = mpsc::channel(buffer);
        let mut links = Links {
            keys,
            client_key,
            listen,
            publish: Vec::new(),
            relays: HashMap::new(),
            tasks: JoinSet::new(),
            inbound,
            listening: Arc::new(Notify::new()),
        };
        links.publish_to(publish);
        (links, events)
    }

    /// Sets the Client's relays: opens the connections that are missing and releases those no longer used.
    fn publish_to(&mut self, publish: Vec<String>) {
        self.publish = publish;
        let (listen, publish) = (&self.listen, &self.publish);
        self.relays
            .retain(|url, _| listen.contains(url) || publish.contains(url));
        for url in listen.iter().chain(publish) {
            if !self.relays.contains_key(url) {
                let (tx, rx) = relay::channel();
                self.tasks.spawn(relay::run(
                    url.clone(),
                    self.keys.clone(),
                    listen.contains(url).then(|| self.listening.clone()),
                    rx,
                    self.inbound.clone(),
                ));
                self.relays.insert(url.clone(), tx);
            }
        }
        while self.tasks.try_join_next().is_some() {}
    }

    /// Encrypts, signs and publishes a whole message, split when it is large. `accepted` is notified once a
    /// relay accepted the last event.
    fn send(&self, message: &[u8], accepted: Option<&Arc<Notify>>) {
        let parts = split(message);
        for (i, part) in parts.iter().enumerate() {
            let content = nip44::encrypt(self.keys.secret_key(), &self.client_key, part, nip44::Version::V2)
                .expect("a plaintext of this profile fits NIP-44");
            // Signed once, so that the event has one id on all relays and the Client drops the copies.
            let signed = relay::sign(&self.keys, self.client_key, &content);
            let taken = Arc::new(AtomicBool::new(false));
            for url in &self.publish {
                // A relay that has been unreachable for long has a full queue: the event is not sent there.
                let _ = self.relays[url].try_send(relay::Publish {
                    content: content.clone(),
                    recipient: self.client_key,
                    signed: signed.clone(),
                    deadline: None,
                    taken: taken.clone(),
                    accepted: accepted.filter(|_| i + 1 == parts.len()).cloned(),
                });
            }
        }
    }

    /// Lets the connections send what is queued and close.
    async fn close(mut self) {
        self.relays.clear();
        let _ = tokio::time::timeout(CLOSE_TIMEOUT, async { while self.tasks.join_next().await.is_some() {} }).await;
    }
}

fn notification(method: &str, params: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"jsonrpc": "2.0", "method": method, "params": params})).expect("JSON value serializes")
}

// ---------------------------------------------------------------------------------------------------------
// One pairing (REMOTE §5.4 to §7)

/// Closes the session when the pairing's task ends or is dropped.
struct Session {
    provider: Arc<Provider>,
    session_id: Id,
    kill: Arc<Notify>,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.provider.end_session(&self.session_id, &self.kill);
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateRelaysParams {
    relays: Vec<String>,
}

struct Pairing {
    session: Session,
    client_id: Id,
    links: Links,
    seen: Seen,
    parts: Reassembly,
    /// The JSON-RPC ids of the requests being handled, with the `delegate_id` of a delegated principal's.
    outstanding: HashMap<String, Option<Id>>,
    requests: JoinSet<(Value, Result<Value, PwcError>)>,
    /// Set for a delegator pairing (REMOTE §4.6).
    delegates: Option<delegate::Delegates>,
}

impl Pairing {
    async fn run(mut self, mut events: mpsc::Receiver<Event>, mut out: mpsc::Receiver<Outbound>) {
        let kill = self.session.kill.clone();
        loop {
            tokio::select! {
                Some(event) = events.recv() => {
                    let Some(message) = self.accept(&event) else { continue };
                    if !self.on_message(&message) {
                        break;
                    }
                }
                Some(o) = out.recv() => self.reply(o),
                Some(done) = self.requests.join_next(), if !self.requests.is_empty() => {
                    if let Ok((id, outcome)) = done {
                        self.outstanding.remove(&id.to_string());
                        self.reply(response(&id, outcome));
                    }
                }
                // The User removed the pairing in the wallet, or an event did not fit the output buffer.
                _ = kill.notified() => {
                    if !self.session.provider.is_paired(&self.client_id) {
                        return;
                    }
                }
            }
        }
        self.links.close().await;
    }

    /// The plaintext of a whole message that `event` carries or completes, if the event passes the checks of
    /// REMOTE §5.3 to §5.6.
    fn accept(&mut self, event: &Event) -> Option<Vec<u8>> {
        let keys = &self.links.keys;
        let own = keys.public_key().to_hex();
        let to_us = event.tags.len() == 1 && event.tags.iter().all(|t| t.as_slice() == ["p", own.as_str()]);
        let in_time = Timestamp::now().as_secs().abs_diff(event.created_at.as_secs()) <= CLOCK_WINDOW_SECS;
        if event.kind != Kind::Custom(KIND)
            || event.pubkey != self.links.client_key
            || !to_us
            || !in_time
            || event.verify().is_err()
            || !self.seen.insert(event.id, Instant::now())
        {
            return None;
        }
        let plain = nip44::decrypt_to_bytes(keys.secret_key(), &event.pubkey, &event.content).ok()?;
        let is_part = serde_json::from_slice::<Value>(&plain).is_ok_and(|v| v.get("pwc_part").is_some());
        if !is_part {
            return Some(plain);
        }
        let envelope: PartEnvelope = serde_json::from_slice(&plain).ok()?;
        self.parts.add(envelope.pwc_part, Instant::now())
    }

    fn reply(&self, o: Outbound) {
        if let Outbound::Frame(mut frame) = o {
            frame.pop(); // the line end of LOCAL §4.1
            self.links.send(&frame, None);
        }
    }

    /// Handles a whole message; false when the pairing ended.
    fn on_message(&mut self, message: &[u8]) -> bool {
        let (id, method, request) = match parse(message) {
            Parsed::ParseError => {
                self.reply(rpc_error(&Value::Null, -32700, "Parse error"));
                return true;
            }
            Parsed::Invalid(id) => {
                self.reply(rpc_error(&id, -32600, "Invalid Request"));
                return true;
            }
            Parsed::Notification => return true,
            Parsed::Request { id, method, params } => (id, method, params),
        };
        let key = id.to_string();
        if self.outstanding.contains_key(&key) {
            self.reply(rpc_error(&id, -32600, "Invalid Request"));
            return true;
        }
        let provider = self.session.provider.clone();
        if !provider.touch_client(&self.client_id) {
            return false;
        }
        match method.as_str() {
            "remote.ping" => self.reply(response(&id, params::<EmptyParams>(request).map(|_| json!({})))),
            "remote.updateRelays" => {
                let relays = params::<UpdateRelaysParams>(request)
                    .and_then(|p| relay_list(&p.relays).map_err(|m| err(ErrorCode::InvalidArgument, m)));
                if let Ok(relays) = &relays {
                    provider.set_client_relays(&self.client_id, relays.clone());
                    self.links.publish_to(relays.clone());
                }
                self.reply(response(&id, relays.map(|_| json!({}))));
            }
            "remote.unpair" => match params::<EmptyParams>(request) {
                Ok(_) => {
                    provider.unpair_client(self.client_id.as_str());
                    self.reply(response(&id, Ok(json!({"unpaired": true}))));
                    return false;
                }
                Err(e) => self.reply(response(&id, Err(e))),
            },
            "remote.openDelegate" | "remote.delegated" | "remote.closeDelegate" => {
                let delegates = match &mut self.delegates {
                    Some(d) if provider.config().delegation => d,
                    _ => {
                        let e = err(
                            ErrorCode::UnsupportedOperation,
                            "This pairing has no delegated principals",
                        );
                        self.reply(response(&id, Err(e)));
                        return true;
                    }
                };
                match method.as_str() {
                    "remote.openDelegate" => {
                        let outcome = delegates.open(&self.session.session_id, request);
                        self.reply(response(&id, outcome));
                    }
                    "remote.closeDelegate" => {
                        let outcome = delegates.close(request);
                        self.reply(response(&id, outcome));
                    }
                    _ => match delegates.request(request) {
                        Ok((delegate_id, session_id, method, params)) => {
                            self.spawn(id, Some(delegate_id), session_id, method, params)
                        }
                        Err(e) => self.reply(response(&id, Err(e))),
                    },
                }
            }
            _ => {
                let session_id = self.session.session_id.clone();
                self.spawn(id, None, session_id, method, request);
            }
        }
        true
    }

    /// Handles a Core request in a session of this pairing, unless the principal or the pairing has too many
    /// unanswered requests.
    fn spawn(&mut self, id: Value, principal: Option<Id>, session_id: Id, method: String, params: Value) {
        let of_principal = self.outstanding.values().filter(|p| **p == principal).count();
        if of_principal >= MAX_OUTSTANDING || self.outstanding.len() >= MAX_PAIRING_OUTSTANDING {
            let e = err(ErrorCode::RateLimited, "Too many unanswered requests");
            self.reply(response(&id, Err(e)));
            return;
        }
        self.outstanding.insert(id.to_string(), principal);
        let provider = self.session.provider.clone();
        // On the blocking pool: the request may wait for the backend lock or a backend call.
        self.requests.spawn(async move {
            let outcome = tokio::task::spawn_blocking(move || provider.handle(&session_id, &method, params))
                .await
                .unwrap_or_else(|_| Err(err(ErrorCode::InternalError, "The request failed")));
            (id, outcome)
        });
    }
}

// ---------------------------------------------------------------------------------------------------------
// The transport

/// The running REMOTE transport of a Provider. Dropping it closes the relay connections; the pairings stay in
/// the Provider's state and are served again by the next `start`.
pub struct Remote {
    provider: Arc<Provider>,
    provider_id: String,
    relays: Vec<String>,
    pairings: Mutex<JoinSet<()>>,
}

/// Serves the Provider's REMOTE pairings and lets it make new ones. `relays` are the relays the Provider
/// listens on for new pairings; an existing pairing keeps the relays it announced in `remote.paired`. Call it
/// inside a Tokio runtime, and keep at most one `Remote` per Provider.
pub fn start(provider: Arc<Provider>, provider_id: &str, relays: &[String]) -> Result<Remote, RemoteError> {
    let remote = Remote {
        relays: relay_list(relays).map_err(RemoteError::InvalidRelay)?,
        provider_id: provider_id.to_string(),
        provider,
        pairings: Mutex::new(JoinSet::new()),
    };
    for (client, record) in remote.provider.remote_clients() {
        let peer = client.remote.clone().expect("a REMOTE pairing");
        let secret = SecretKey::from_slice(&record.transport_key).expect("a stored transport key");
        let client_key = PublicKey::from_hex(&peer.client_key).expect("a stored Client key");
        let links = Links::new(
            Keys::new(secret),
            client_key,
            record.relays.clone(),
            peer.relays,
            remote.provider.config().event_buffer,
        );
        remote.serve(&client, record.session_id, links);
    }
    Ok(remote)
}

impl Remote {
    fn serve(&self, client: &PairedClient, session_id: Id, (links, events): (Links, mpsc::Receiver<Event>)) {
        let (out, out_rx) = mpsc::channel(self.provider.config().event_buffer);
        let kill = Arc::new(Notify::new());
        self.provider.resume_session(&session_id, client, out, kill.clone());
        let pairing = Pairing {
            session: Session {
                provider: self.provider.clone(),
                session_id,
                kill,
            },
            client_id: client.client_id.clone(),
            links,
            seen: Seen::default(),
            parts: Reassembly::new(MAX_MESSAGE_BYTES),
            outstanding: HashMap::new(),
            requests: JoinSet::new(),
            delegates: client
                .delegator
                .then(|| delegate::Delegates::new(self.provider.clone())),
        };
        self.pairings.lock().spawn(pairing.run(events, out_rx));
    }

    /// Pairs with the Client whose pairing URI the User scanned or opened (REMOTE §4): shows the pairing
    /// prompt with the SAS, and on approval sends `remote.paired` and starts serving the Client.
    pub async fn pair(&self, uri: &str) -> Result<PairedClient, RemoteError> {
        let uri = parse_uri(uri).map_err(RemoteError::InvalidUri)?;
        let keys = Keys::generate();
        let client_key = uri.client_key.to_hex();
        let request = RemotePairingRequest {
            claimed_name: uri.name.clone(),
            relays: uri.relays.clone(),
            sas: sas(uri.client_key.as_bytes(), keys.public_key().as_bytes(), &uri.secret),
            client_key: client_key.clone(),
            delegator: uri.delegator,
        };
        let secret = Hex(uri.secret.to_vec());
        let buffer = self.provider.config().event_buffer;
        let refused = if uri.delegator && !self.provider.config().delegation {
            Some(RemoteError::DelegationDisabled)
        } else {
            match self.provider.remote_pairing_prompt(request).await {
                Ok(()) => None,
                Err(e) if e.code == ErrorCode::OperationExpired => return Err(RemoteError::Expired),
                Err(_) => Some(RemoteError::Refused),
            }
        };
        if let Some(refused) = refused {
            let (links, _) = Links::new(keys, uri.client_key, Vec::new(), uri.relays, buffer);
            links.send(
                &notification("remote.pairingRejected", json!({ "secret": secret })),
                None,
            );
            tokio::spawn(links.close());
            return Err(refused);
        }
        let (client_id, session_id) = (Id::random("cl"), Id::random("ss"));
        let config = self.provider.config();
        let mut paired = json!({
            "secret": secret,
            "client_id": client_id,
            "session_id": session_id,
            "pwc_version": "0.2.1",
            "provider_id": self.provider_id,
            "provider": {"name": config.provider_name, "version": config.provider_version},
            "relays": self.relays,
            "max_message_bytes": MAX_MESSAGE_BYTES,
        });
        if uri.delegator {
            paired["delegator"] = json!(true);
        }
        let transport_key = keys.secret_key().to_secret_bytes();
        let links = Links::new(keys, uri.client_key, self.relays.clone(), uri.relays.clone(), buffer);
        let accepted = Arc::new(Notify::new());
        let announce = async {
            // The Client answers on the Provider's relays as soon as it has the message.
            links.0.listening.notified().await;
            links.0.send(&notification("remote.paired", paired), Some(&accepted));
            accepted.notified().await;
        };
        if tokio::time::timeout(SEND_TIMEOUT, announce).await.is_err() {
            return Err(RemoteError::RelayUnavailable);
        }
        let peer = RemotePeer {
            client_key,
            relays: uri.relays,
        };
        let record = RemoteRecord {
            transport_key,
            session_id: session_id.clone(),
            relays: self.relays.clone(),
        };
        let client = self
            .provider
            .register_remote_client(client_id, uri.name, peer, record, uri.delegator);
        self.serve(&client, session_id, links);
        Ok(client)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vectors(name: &str) -> Value {
        let path = format!("{}/../pwc-testkit/vectors/misc.json", env!("CARGO_MANIFEST_DIR"));
        let all: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        all[name]["vectors"].clone()
    }

    fn bytes<const N: usize>(v: &Value) -> [u8; N] {
        bitcoin::hex::FromHex::from_hex(v.as_str().unwrap()).unwrap()
    }

    #[test]
    fn r03_sas_vectors() {
        for v in vectors("remote_sas").as_array().unwrap() {
            let sas = sas(
                &bytes(&v["client_key"]),
                &bytes(&v["provider_key"]),
                &bytes(&v["secret"]),
            );
            assert_eq!(json!(sas), v["sas"], "{}", v["id"]);
        }
        assert_eq!(
            sas(
                &[0x11; 32],
                &[0x22; 32],
                &bytes(&json!("00112233445566778899aabbccddeeff"))
            ),
            "084418"
        );
    }

    fn part(plaintext: &[u8]) -> Part {
        serde_json::from_slice::<PartEnvelope>(plaintext).unwrap().pwc_part
    }

    #[test]
    fn r09_split_vectors_and_reassembly_in_any_order() {
        for v in vectors("remote_split").as_array().unwrap() {
            let message = vec![b'x'; v["message_bytes"].as_u64().unwrap() as usize];
            assert_eq!(json!(split(&message).len()), v["parts"], "{}", v["id"]);
        }
        let message: Vec<u8> = (0..20_000u32).map(|i| (i % 251) as u8).collect();
        let parts = split(&message);
        assert_eq!(parts.len(), 4);
        let now = Instant::now();
        for order in [[0, 1, 2, 3], [3, 2, 1, 0], [2, 0, 3, 1]] {
            let mut r = Reassembly::new(MAX_MESSAGE_BYTES);
            let mut whole = None;
            for (n, i) in order.into_iter().enumerate() {
                let p = part(&parts[i]);
                assert!(p.data.0.len() <= PART_BYTES && p.count == 4 && p.index as usize == i);
                assert!(whole.is_none());
                whole = r.add(p, now);
                assert_eq!(whole.is_some(), n == 3);
            }
            assert_eq!(whole.unwrap(), message);
            assert_eq!((r.held, r.messages.len()), (0, 0));
        }
        assert_eq!(split(&message[..8192]), vec![message[..8192].to_vec()]);
    }

    fn raw(message_id: u8, index: u32, count: u32, len: usize) -> Part {
        Part {
            message_id: Hex(vec![message_id; 16]),
            index,
            count,
            data: Base64(vec![index as u8; len]),
        }
    }

    #[test]
    fn r10_parts_not_complete_within_120_seconds_are_dropped() {
        let start = Instant::now();
        let mut r = Reassembly::new(MAX_MESSAGE_BYTES);
        assert!(r.add(raw(1, 0, 2, 10), start).is_none());
        assert!(r.add(raw(2, 0, 2, 10), start + Duration::from_secs(60)).is_none());
        // 120 seconds after the first part of message 1: its parts are gone, and the last part does not complete it
        assert!(r.add(raw(1, 1, 2, 10), start + PART_TIMEOUT).is_none());
        assert_eq!(r.held, 20);
        // message 2 is still in time
        let whole = r.add(raw(2, 1, 2, 10), start + Duration::from_secs(179)).unwrap();
        assert_eq!(whole.len(), 20);
        // in time: one second less
        let mut r = Reassembly::new(MAX_MESSAGE_BYTES);
        assert!(r.add(raw(1, 0, 2, 10), start).is_none());
        assert!(r.add(raw(1, 1, 2, 10), start + Duration::from_secs(119)).is_some());
    }

    #[test]
    fn r11_a_message_above_the_limit_is_dropped() {
        let now = Instant::now();
        let mut r = Reassembly::new(100);
        assert!(r.add(raw(1, 0, 3, 50), now).is_none());
        assert!(r.add(raw(1, 1, 3, 50), now).is_none());
        // the third part would make 101 bytes: the message is dropped
        assert!(r.add(raw(1, 2, 3, 1), now).is_none());
        assert_eq!((r.held, r.messages.len()), (0, 0));
        // exactly the limit
        assert!(r.add(raw(2, 0, 2, 50), now).is_none());
        assert_eq!(r.add(raw(2, 1, 2, 50), now).unwrap().len(), 100);
        // unfinished messages count together
        assert!(r.add(raw(3, 0, 2, 60), now).is_none());
        assert!(r.add(raw(4, 0, 2, 60), now).is_none());
        assert_eq!((r.held, r.messages.len()), (60, 1));
    }

    #[test]
    fn malformed_parts_are_dropped() {
        let now = Instant::now();
        let mut r = Reassembly::new(MAX_MESSAGE_BYTES);
        assert!(r.add(raw(1, 0, 2, 10), now).is_none());
        // a `count` that differs from earlier parts, a repeated index
        assert!(r.add(raw(1, 1, 3, 10), now).is_none());
        assert!(r.add(raw(1, 0, 2, 10), now).is_none());
        assert_eq!(r.held, 10);
        assert!(r.add(raw(1, 1, 2, 10), now).is_some());
        // fewer than 2 parts, an index outside the count, a message id that is not 16 bytes
        assert!(r.add(raw(5, 0, 1, 10), now).is_none());
        assert!(r.add(raw(5, 2, 2, 10), now).is_none());
        let mut short = raw(5, 0, 2, 10);
        short.message_id = Hex(vec![5; 15]);
        assert!(r.add(short, now).is_none());
        assert!(r.messages.is_empty());
        for bad in [
            r#"{"pwc_part":{"message_id":"00112233445566778899aabbccddeeff","index":0,"count":2,"data":""}}"#,
            r#"{"pwc_part":{"message_id":"00112233445566778899AABBCCDDEEFF","index":0,"count":2,"data":"AA=="}}"#,
            r#"{"pwc_part":{"message_id":"00112233445566778899aabbccddeeff","index":-1,"count":2,"data":"AA=="}}"#,
            r#"{"pwc_part":{"message_id":"00112233445566778899aabbccddeeff","index":0,"count":2,"data":"AA==","x":1}}"#,
            r#"{"pwc_part":{"message_id":"00112233445566778899aabbccddeeff","index":0,"count":2}}"#,
        ] {
            assert!(serde_json::from_str::<PartEnvelope>(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn r08_an_event_id_is_remembered_for_600_seconds() {
        let start = Instant::now();
        let (a, b) = (EventId::from_byte_array([1; 32]), EventId::from_byte_array([2; 32]));
        let mut seen = Seen::default();
        assert!(seen.insert(a, start));
        assert!(!seen.insert(a, start + Duration::from_secs(599)));
        assert!(seen.insert(b, start + Duration::from_secs(599)));
        assert!(seen.insert(a, start + ID_MEMORY));
        assert_eq!(seen.ids.len(), 2);
        assert_eq!(seen.order.len(), 2);
    }

    #[test]
    fn pairing_uri_of_the_specification() {
        let key = Keys::generate().public_key();
        let uri = format!(
            "pwc-remote://{}?v=1&secret=00112233445566778899aabbccddeeff&relay=wss%3A%2F%2Frelay.example.com&relay=wss%3A%2F%2Fb.example.com%2Fpath&name=Example%20Trader%2B&return=app%3A%2F%2Fback&relay=wss%3A%2F%2Frelay.example.com",
            key.to_hex()
        );
        let p = parse_uri(&uri).unwrap();
        assert_eq!(p.client_key, key);
        assert_eq!(p.secret, bytes::<16>(&json!("00112233445566778899aabbccddeeff")));
        assert_eq!(p.relays, ["wss://relay.example.com", "wss://b.example.com/path"]);
        assert_eq!(p.name.as_str(), "Example Trader+");
        assert!(parse_uri(&uri.replace("Trader%2B", "Trader+")).is_ok_and(|p| p.name.as_str() == "Example Trader+"));
    }
}
