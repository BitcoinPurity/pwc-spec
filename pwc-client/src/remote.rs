//! The Client side of the REMOTE transport v0.1.0: pairing by URI and SAS, signed and encrypted events over
//! Nostr relays, replay protection, splitting of large messages, and the `remote.*` methods.

mod relay;

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use nostr::event::{Event, EventId, Kind};
use nostr::key::{Keys, PublicKey, SecretKey};
use nostr::nips::nip44;
use nostr::types::{RelayUrl, Timestamp};
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::{JoinHandle, JoinSet};

use crate::client::{Client, Transport};
use crate::credential::{RemotePairing, RemotePairingStore};
use crate::error::{Error, ErrorCode, PwcError};
use crate::local::{hex, random, rpc_error, valid_provider_id};
use crate::types::{HelloInfo, LocalProvider, PwcEvent};

pub const PROTOCOL: &str = "pwc-remote/1";
/// The event kind of REMOTE §5.1.
pub const KIND: u16 = 27180;
/// The most relays a relay list may name.
pub const MAX_RELAYS: usize = 8;
/// The largest reassembled message a Client accepts (REMOTE §5.6).
const MAX_MESSAGE_BYTES: usize = 16_777_216;

const SPLIT_ABOVE: usize = 8192;
const PART_BYTES: usize = 6000;
const CLOCK_WINDOW_SECS: u64 = 300;
const ID_MEMORY: Duration = Duration::from_secs(600);
const PART_TIMEOUT: Duration = Duration::from_secs(120);
/// How long a pairing URI is valid (REMOTE §4.1).
const OFFER_VALIDITY: Duration = Duration::from_secs(600);
/// After this long without a response, a request fails with `PROVIDER_UNAVAILABLE` (REMOTE §8).
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// How long it may take until one relay has the subscription, for an offer and for new relays of the Client.
const SUBSCRIBE_TIMEOUT: Duration = Duration::from_secs(10);
/// How long the connections of a closed link may take to send what is queued and close.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(4);
const EVENT_BUFFER: usize = 256;

/// Everything but the unreserved characters of a URI is percent-encoded in the pairing URI.
const QUERY: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');

/// The short authentication string of REMOTE §4.4.
pub fn sas(client_key: &[u8; 32], provider_key: &[u8; 32], secret: &[u8; 16]) -> String {
    let h = Sha256::new()
        .chain_update(b"PWC-REMOTE-1 sas\0")
        .chain_update(client_key)
        .chain_update(provider_key)
        .chain_update(secret)
        .finalize();
    format!("{:06}", u32::from_be_bytes([h[0], h[1], h[2], h[3]]) % 1_000_000)
}

fn unhex<const N: usize>(s: &str) -> Option<[u8; N]> {
    if s.len() != 2 * N || !s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        return None;
    }
    let mut out = [0u8; N];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

/// An error that the library reports in the Provider's place.
fn pwc(code: ErrorCode, message: &str) -> Error {
    Error::Pwc(PwcError {
        retryable: (code == ErrorCode::ProviderUnavailable).then_some(true),
        code,
        message: message.into(),
        details: None,
    })
}

/// A relay list: 1 to `MAX_RELAYS` different `wss:` URLs. `ws:` is accepted for a loopback host only.
fn relay_list(relays: &[String]) -> Result<Vec<String>, Error> {
    let invalid = |why: String| Error::Protocol(format!("invalid relay list: {why}"));
    let mut list: Vec<String> = Vec::new();
    for r in relays {
        let usable = !r.contains(char::is_whitespace)
            && RelayUrl::parse(r).is_ok_and(|u| u.scheme().is_secure() || u.is_localhost());
        if !usable {
            return Err(invalid(format!("{r:?} is not a wss: URL")));
        }
        if !list.contains(r) {
            list.push(r.clone());
        }
    }
    if list.is_empty() || list.len() > MAX_RELAYS {
        return Err(invalid(format!(
            "{} relays; 1 to {MAX_RELAYS} are accepted",
            list.len()
        )));
    }
    Ok(list)
}

// ---------------------------------------------------------------------------------------------------------
// Large messages (REMOTE §5.6)

/// The plaintexts that carry `message`: itself, or its parts.
fn split(message: &[u8]) -> Vec<Vec<u8>> {
    if message.len() <= SPLIT_ABOVE {
        return vec![message.to_vec()];
    }
    let message_id = hex(&random::<16>());
    let count = message.len().div_ceil(PART_BYTES);
    message
        .chunks(PART_BYTES)
        .enumerate()
        .map(|(index, slice)| {
            let part =
                json!({"message_id": message_id, "index": index, "count": count, "data": STANDARD.encode(slice)});
            serde_json::to_vec(&json!({ "pwc_part": part })).expect("a JSON value serializes")
        })
        .collect()
}

struct Part {
    message_id: [u8; 16],
    index: u32,
    count: u32,
    data: Vec<u8>,
}

/// The part that `plaintext` is, if it is a well-formed one.
fn part(plaintext: &[u8]) -> Option<Part> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Envelope {
        pwc_part: Wire,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Wire {
        message_id: String,
        index: u32,
        count: u32,
        data: String,
    }
    let wire = serde_json::from_slice::<Envelope>(plaintext).ok()?.pwc_part;
    Some(Part {
        message_id: unhex(&wire.message_id)?,
        index: wire.index,
        count: wire.count,
        data: STANDARD.decode(wire.data).ok().filter(|d| !d.is_empty())?,
    })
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
    messages: HashMap<[u8; 16], Partial>,
}

impl Reassembly {
    fn new(limit: usize) -> Self {
        Reassembly {
            limit,
            held: 0,
            messages: HashMap::new(),
        }
    }

    fn forget(&mut self, message_id: &[u8; 16]) {
        if let Some(m) = self.messages.remove(message_id) {
            self.held -= m.slices.values().map(Vec::len).sum::<usize>();
        }
    }

    /// Takes a part that arrived at `now`; returns the message it completes.
    fn add(&mut self, part: Part, now: Instant) -> Option<Vec<u8>> {
        let late: Vec<[u8; 16]> = self
            .messages
            .iter()
            .filter(|(_, m)| now.duration_since(m.first) >= PART_TIMEOUT)
            .map(|(id, _)| *id)
            .collect();
        late.iter().for_each(|id| self.forget(id));
        let Part {
            message_id: id,
            index,
            count,
            data,
        } = part;
        if count < 2 || index >= count {
            return None;
        }
        if self.held + data.len() > self.limit {
            self.forget(&id);
            return None;
        }
        let message = self.messages.entry(id).or_insert_with(|| Partial {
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

/// Whether `event` is an event of this profile to `keys` that is in time, verifies and was not accepted
/// before (REMOTE §5.1, §5.4, §5.5). The caller checks its author.
fn acceptable(keys: &Keys, event: &Event, seen: &mut Seen) -> bool {
    let own = keys.public_key().to_hex();
    let to_us = event.tags.len() == 1 && event.tags.iter().all(|t| t.as_slice() == ["p", own.as_str()]);
    let in_time = Timestamp::now().as_secs().abs_diff(event.created_at.as_secs()) <= CLOCK_WINDOW_SECS;
    event.kind == Kind::Custom(KIND)
        && to_us
        && in_time
        && event.verify().is_ok()
        && seen.insert(event.id, Instant::now())
}

// ---------------------------------------------------------------------------------------------------------
// The relay connections of one offer or pairing (REMOTE §5.1 to §5.3)

struct Links {
    keys: Keys,
    /// The relays of the Provider, to which the Client publishes.
    publish: Vec<String>,
    /// The connections, and whether each subscribes.
    relays: HashMap<String, (bool, mpsc::Sender<relay::Publish>)>,
    tasks: JoinSet<()>,
    inbound: mpsc::Sender<Event>,
}

impl Links {
    /// The receiver gets the events the Client's relays deliver, unverified.
    fn new(keys: Keys) -> (Links, mpsc::Receiver<Event>) {
        let (inbound, events) = mpsc::channel(EVENT_BUFFER);
        let links = Links {
            keys,
            publish: Vec::new(),
            relays: HashMap::new(),
            tasks: JoinSet::new(),
            inbound,
        };
        (links, events)
    }

    /// Sets the relays the Client listens on and those it publishes to: opens the connections that are
    /// missing and releases those no longer used. The flag is set once a connection opened here for `listen`
    /// has the subscription, and at once if none was opened.
    fn set(&mut self, listen: &[String], publish: Vec<String>) -> watch::Receiver<bool> {
        let (subscribed, flag) = watch::channel(false);
        self.relays
            .retain(|url, (listens, _)| *listens == listen.contains(url) && (*listens || publish.contains(url)));
        let mut opened = false;
        for url in listen.iter().chain(&publish) {
            if !self.relays.contains_key(url) {
                let listens = listen.contains(url);
                opened |= listens;
                let (tx, rx) = relay::channel();
                self.tasks.spawn(relay::run(
                    url.clone(),
                    self.keys.clone(),
                    listens.then(|| subscribed.clone()),
                    rx,
                    self.inbound.clone(),
                ));
                self.relays.insert(url.clone(), (listens, tx));
            }
        }
        if !opened {
            subscribed.send_replace(true);
        }
        self.publish = publish;
        while self.tasks.try_join_next().is_some() {}
        flag
    }

    /// Encrypts, signs and publishes a whole message, split when it is large.
    fn send(&self, recipient: &PublicKey, message: &[u8]) {
        for part in split(message) {
            let content = nip44::encrypt(self.keys.secret_key(), recipient, part, nip44::Version::V2)
                .expect("a plaintext of this profile fits NIP-44");
            // Signed once, so that the event has one id on all relays and the Provider drops the copies.
            let signed = relay::sign(&self.keys, *recipient, &content);
            let taken = Arc::new(AtomicBool::new(false));
            for url in &self.publish {
                // A relay that has been unreachable for long has a full queue: the event is not sent there.
                let _ = self.relays[url].1.try_send(relay::Publish {
                    content: content.clone(),
                    recipient: *recipient,
                    signed: signed.clone(),
                    taken: taken.clone(),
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

// ---------------------------------------------------------------------------------------------------------
// A pairing in use (REMOTE §5.4 to §8)

type Waiting = HashMap<u64, oneshot::Sender<Result<Value, Error>>>;

/// What the reader task shares with the callers. `links`, `waiting` and `events` are `None` once the link is
/// closed.
struct Shared {
    keys: Keys,
    provider_key: PublicKey,
    store: Arc<dyn RemotePairingStore>,
    pairing: Mutex<RemotePairing>,
    links: Mutex<Option<Links>>,
    waiting: Mutex<Option<Waiting>>,
    events: Mutex<Option<broadcast::Sender<PwcEvent>>>,
    next_id: AtomicU64,
    /// Set once a relay of the Client has the subscription.
    subscribed: watch::Receiver<bool>,
}

impl Shared {
    fn close(&self) -> Option<Links> {
        self.waiting.lock().unwrap().take();
        self.events.lock().unwrap().take();
        self.links.lock().unwrap().take()
    }

    /// Opens and releases connections for `listen` and the Provider's relays of `pairing`.
    fn listen(&self, pairing: &RemotePairing, listen: &[String]) -> Result<watch::Receiver<bool>, Error> {
        match self.links.lock().unwrap().as_mut() {
            Some(links) => Ok(links.set(listen, pairing.provider_relays.clone())),
            None => Err(Error::ConnectionClosed),
        }
    }

    /// `remote.relaysChanged` (REMOTE §5.2): the Client publishes to the Provider's new relays.
    fn relays_changed(&self, relays: Vec<String>) {
        let mut pairing = self.pairing.lock().unwrap();
        pairing.provider_relays = relays;
        if self.listen(&pairing, &pairing.relays).is_ok() {
            // Without the store the new relays hold until the application ends.
            let _ = self.store.save(&pairing);
        }
    }

    fn dispatch(&self, frame: Value) {
        if let Some(id) = frame.get("id").and_then(Value::as_u64) {
            let waiter = self.waiting.lock().unwrap().as_mut().and_then(|w| w.remove(&id));
            if let Some(waiter) = waiter {
                let _ = waiter.send(match frame.get("result") {
                    Some(r) => Ok(r.clone()),
                    None => Err(rpc_error(&frame["error"])),
                });
            }
        } else if frame["method"] == "pwc.event" {
            if let Ok(event) = PwcEvent::deserialize(&frame["params"]) {
                if let Some(events) = self.events.lock().unwrap().as_ref() {
                    let _ = events.send(event);
                }
            }
        } else if frame["method"] == "remote.relaysChanged" {
            let relays = Vec::<String>::deserialize(&frame["params"]["relays"]);
            if let Some(relays) = relays.ok().and_then(|r| relay_list(&r).ok()) {
                self.relays_changed(relays);
            }
        }
    }
}

async fn read_loop(mut inbound: mpsc::Receiver<Event>, shared: Arc<Shared>, mut seen: Seen) {
    let mut parts = Reassembly::new(MAX_MESSAGE_BYTES);
    while let Some(event) = inbound.recv().await {
        if event.pubkey != shared.provider_key || !acceptable(&shared.keys, &event, &mut seen) {
            continue;
        }
        let Ok(plain) = nip44::decrypt_to_bytes(shared.keys.secret_key(), &event.pubkey, &event.content) else {
            continue;
        };
        let whole = match serde_json::from_slice::<Value>(&plain) {
            Ok(v) if v.get("pwc_part").is_some() => {
                let Some(bytes) = part(&plain).and_then(|p| parts.add(p, Instant::now())) else {
                    continue;
                };
                serde_json::from_slice(&bytes)
            }
            other => other,
        };
        if let Ok(frame) = whole {
            shared.dispatch(frame);
        }
    }
    shared.close();
}

/// The relay connections of a pairing with their reader task. Dropping it closes them.
pub(crate) struct Link {
    shared: Arc<Shared>,
    reader: JoinHandle<()>,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

fn hello(pairing: &RemotePairing) -> HelloInfo {
    HelloInfo {
        protocol: PROTOCOL.into(),
        pwc_version: pairing.pwc_version.clone(),
        provider_id: pairing.provider_id.clone(),
        provider: pairing.provider.clone(),
        max_frame_bytes: pairing.max_message_bytes,
        delegation: false,
    }
}

impl Link {
    /// Serves `pairing` on connections that exist: those of its offer, or new ones.
    fn start(
        keys: Keys,
        provider_key: PublicKey,
        pairing: RemotePairing,
        store: Arc<dyn RemotePairingStore>,
        (mut links, inbound): (Links, mpsc::Receiver<Event>),
        seen: Seen,
    ) -> Client {
        let subscribed = links.set(&pairing.relays, pairing.provider_relays.clone());
        let (hello, client_id, session_id) = (hello(&pairing), pairing.client_id.clone(), pairing.session_id.clone());
        let shared = Arc::new(Shared {
            keys,
            provider_key,
            store,
            pairing: Mutex::new(pairing),
            links: Mutex::new(Some(links)),
            waiting: Mutex::new(Some(HashMap::new())),
            events: Mutex::new(Some(broadcast::channel(EVENT_BUFFER).0)),
            // A session outlives the process, and so can the answer to a request of an earlier run: the
            // ids of this run start where it will not be taken for the answer to a new request.
            next_id: AtomicU64::new(u64::from(u32::from_le_bytes(random())) << 16),
            subscribed,
        });
        let link = Link {
            reader: tokio::spawn(read_loop(inbound, shared.clone(), seen)),
            shared,
        };
        Client::new(Transport::Remote(link), hello, client_id, session_id)
    }

    pub(crate) async fn request(&self, method: &str, params: Value) -> Result<Value, Error> {
        if !params.is_object() {
            return Err(Error::Protocol("params must be an object".into()));
        }
        let shared = &self.shared;
        let id = shared.next_id.fetch_add(1, Ordering::Relaxed);
        let message = serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .expect("a JSON value serializes");
        if message.len() as u64 > shared.pairing.lock().unwrap().max_message_bytes {
            return Err(Error::FrameTooLarge);
        }
        let (tx, rx) = oneshot::channel();
        match shared.waiting.lock().unwrap().as_mut() {
            Some(waiting) => waiting.insert(id, tx),
            None => return Err(Error::ConnectionClosed),
        };
        let answer = async {
            // The response comes to the Client's relays: one sent before they have the subscription is lost.
            let _ = shared.subscribed.clone().wait_for(|s| *s).await;
            match shared.links.lock().unwrap().as_ref() {
                Some(links) => links.send(&shared.provider_key, &message),
                None => return Err(Error::ConnectionClosed),
            }
            rx.await.unwrap_or(Err(Error::ConnectionClosed))
        };
        match tokio::time::timeout(REQUEST_TIMEOUT, answer).await {
            Ok(result) => result,
            Err(_) => {
                if let Some(waiting) = shared.waiting.lock().unwrap().as_mut() {
                    waiting.remove(&id);
                }
                Err(pwc(
                    ErrorCode::ProviderUnavailable,
                    "The wallet did not answer in 30 seconds",
                ))
            }
        }
    }

    /// A receiver of the events that arrive from now on; already closed if the link is.
    pub(crate) fn subscribe(&self) -> broadcast::Receiver<PwcEvent> {
        match self.shared.events.lock().unwrap().as_ref() {
            Some(events) => events.subscribe(),
            None => broadcast::channel(1).1,
        }
    }

    /// `remote.updateRelays` (REMOTE §6). The Provider answers on the new relays, so the Client listens on
    /// them before it asks, and on the old ones until the Provider answered.
    pub(crate) async fn update_relays(&self, relays: Vec<String>) -> Result<(), Error> {
        let relays = relay_list(&relays)?;
        let shared = &self.shared;
        let (old, mut subscribed) = {
            let pairing = shared.pairing.lock().unwrap();
            let both: Vec<String> = pairing.relays.iter().chain(&relays).cloned().collect();
            (pairing.relays.clone(), shared.listen(&pairing, &both)?)
        };
        let ready = tokio::time::timeout(SUBSCRIBE_TIMEOUT, subscribed.wait_for(|s| *s))
            .await
            .is_ok_and(|r| r.is_ok());
        let result = match ready {
            true => self
                .request("remote.updateRelays", json!({ "relays": relays }))
                .await
                .map(drop),
            false => Err(Error::Io("no relay of the new list could be reached".into())),
        };
        let mut pairing = shared.pairing.lock().unwrap();
        if result.is_ok() {
            pairing.relays = relays;
        }
        shared.listen(&pairing, if result.is_ok() { &pairing.relays } else { &old })?;
        result.and_then(|_| shared.store.save(&pairing))
    }

    /// `remote.unpair` (REMOTE §6): the pairing ends, and its transport key is deleted with it.
    pub(crate) async fn unpair(&self) -> Result<(), Error> {
        self.request("remote.unpair", json!({})).await?;
        let provider_id = self.shared.pairing.lock().unwrap().provider_id.clone();
        let deleted = self.shared.store.delete(&provider_id);
        self.close().await;
        deleted
    }

    pub(crate) async fn close(&self) {
        let links = self.shared.close();
        self.reader.abort();
        if let Some(links) = links {
            links.close().await;
        }
    }
}

/// Serves the pairing that `store` holds for `provider_id`, on new connections.
pub(crate) fn connect(provider_id: &str, store: Arc<dyn RemotePairingStore>) -> Result<Client, Error> {
    let mut pairing = store.load(provider_id)?.ok_or(Error::NotPaired)?;
    let damaged = |what: &str| Error::Protocol(format!("the stored pairing has a malformed {what}"));
    let secret = unhex::<32>(&pairing.transport_key)
        .and_then(|k| SecretKey::from_slice(&k).ok())
        .ok_or_else(|| damaged("transport_key"))?;
    let provider_key = unhex::<32>(&pairing.provider_key)
        .and_then(|k| PublicKey::from_slice(&k).ok())
        .ok_or_else(|| damaged("provider_key"))?;
    pairing.relays = relay_list(&pairing.relays)?;
    pairing.provider_relays = relay_list(&pairing.provider_relays)?;
    let keys = Keys::new(secret);
    let links = Links::new(keys.clone());
    Ok(Link::start(keys, provider_key, pairing, store, links, Seen::default()))
}

// ---------------------------------------------------------------------------------------------------------
// Pairing (REMOTE §4)

/// What the Provider answered to a pairing URI. Show `sas` to the User, who compares it with the digits in the
/// wallet's prompt; the rest is what the Provider says about itself and is unverified.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct RemoteAnswer {
    pub sas: String,
    pub provider_id: String,
    pub provider: LocalProvider,
    pub pwc_version: String,
}

/// The parameters of `remote.paired` (REMOTE §4.3) that a Client uses.
#[derive(Deserialize)]
struct Paired {
    client_id: String,
    session_id: String,
    pwc_version: String,
    provider_id: String,
    provider: LocalProvider,
    relays: Vec<String>,
    max_message_bytes: u64,
}

/// An offer that is not over.
struct Listening {
    keys: Keys,
    secret: [u8; 16],
    relays: Vec<String>,
    links: Links,
    inbound: mpsc::Receiver<Event>,
    seen: Seen,
    expires: tokio::time::Instant,
    /// The `remote.paired` that was accepted, and its author.
    answer: Option<(Paired, PublicKey)>,
}

impl Listening {
    /// The first `remote.paired` with the offer's `secret`, and its author (REMOTE §4.3).
    async fn answer(&mut self) -> Result<(Paired, PublicKey), Error> {
        let secret = json!(hex(&self.secret));
        loop {
            let expired = || pwc(ErrorCode::OperationExpired, "The pairing URI is older than 10 minutes");
            if tokio::time::Instant::now() >= self.expires {
                return Err(expired());
            }
            let event = match tokio::time::timeout_at(self.expires, self.inbound.recv()).await {
                Ok(Some(event)) => event,
                Ok(None) => return Err(Error::ConnectionClosed),
                Err(_) => return Err(expired()),
            };
            if !acceptable(&self.keys, &event, &mut self.seen) {
                continue;
            }
            let Ok(plain) = nip44::decrypt_to_bytes(self.keys.secret_key(), &event.pubkey, &event.content) else {
                continue;
            };
            let Ok(v) = serde_json::from_slice::<Value>(&plain) else {
                continue;
            };
            if v.get("id").is_some() || v["params"]["secret"] != secret {
                continue;
            }
            match v["method"].as_str() {
                Some("remote.pairingRejected") => {
                    return Err(pwc(ErrorCode::UserRejected, "The pairing was refused in the wallet"))
                }
                Some("remote.paired") => {
                    let mut paired = Paired::deserialize(&v["params"])
                        .map_err(|e| Error::Protocol(format!("params of remote.paired: {e}")))?;
                    if !valid_provider_id(&paired.provider_id) {
                        return Err(Error::Protocol("malformed provider_id".into()));
                    }
                    paired.relays = relay_list(&paired.relays)?;
                    return Ok((paired, event.pubkey));
                }
                _ => {}
            }
        }
    }

    fn sas(&self, paired: &Paired, provider_key: &PublicKey) -> RemoteAnswer {
        RemoteAnswer {
            sas: sas(self.keys.public_key().as_bytes(), provider_key.as_bytes(), &self.secret),
            provider_id: paired.provider_id.clone(),
            provider: paired.provider.clone(),
            pwc_version: paired.pwc_version.clone(),
        }
    }
}

/// A pairing in the making (REMOTE §4): a new transport key and `secret`, and the relays on which the
/// Provider's answer is awaited.
///
/// Show `uri()` as a QR code or link, call `wait()`, show the SAS it returns, and call `confirm` only when
/// the User said that the wallet shows the same digits; otherwise call `discard` and tell the User to remove
/// the pairing in the wallet.
#[cfg_attr(feature = "uniffi", derive(uniffi::Object))]
pub struct RemoteOffer {
    uri: String,
    /// `None` once the offer is over.
    listening: tokio::sync::Mutex<Option<Listening>>,
    /// Set by `discard`, which a `wait` in progress would otherwise keep waiting.
    discarded: watch::Sender<bool>,
}

impl RemoteOffer {
    /// Makes the offer and subscribes on `relays`, 1 to 8 `wss:` URLs on which the Client listens from now
    /// on. `client_name` is what the wallet shows, as unverified. The URI is valid for 10 minutes.
    pub async fn open(client_name: &str, relays: Vec<String>) -> Result<RemoteOffer, Error> {
        let relays = relay_list(&relays)?;
        if !(1..=256).contains(&client_name.chars().count()) || client_name.chars().any(char::is_control) {
            return Err(Error::Protocol("client_name is not a display text".into()));
        }
        let keys = Keys::generate();
        let secret: [u8; 16] = random();
        let (mut links, inbound) = Links::new(keys.clone());
        // The Provider answers on these relays, and its answer is not repeated.
        let ready = tokio::time::timeout(SUBSCRIBE_TIMEOUT, links.set(&relays, Vec::new()).wait_for(|s| *s))
            .await
            .is_ok_and(|r| r.is_ok());
        if !ready {
            return Err(Error::Io("no relay of the list could be reached".into()));
        }
        let encode = |s: &str| utf8_percent_encode(s, QUERY).to_string();
        let listed: String = relays.iter().map(|r| format!("&relay={}", encode(r))).collect();
        let uri = format!(
            "pwc-remote://{}?v=1&secret={}{listed}&name={}",
            keys.public_key().to_hex(),
            hex(&secret),
            encode(client_name)
        );
        let listening = Listening {
            keys,
            secret,
            relays,
            links,
            inbound,
            seen: Seen::default(),
            expires: tokio::time::Instant::now() + OFFER_VALIDITY,
            answer: None,
        };
        Ok(RemoteOffer {
            uri,
            listening: tokio::sync::Mutex::new(Some(listening)),
            discarded: watch::channel(false).0,
        })
    }

    /// Saves the pairing in `store` and returns its `Client`. Call it only when the User confirmed the SAS
    /// (REMOTE §4.4). `NotPaired` before `wait` returned the Provider's answer.
    pub async fn confirm(&self, store: Arc<dyn RemotePairingStore>) -> Result<Client, Error> {
        let mut offer = self.listening.lock().await;
        let listening = offer.as_ref().ok_or(Error::ConnectionClosed)?;
        let (paired, provider_key) = listening.answer.as_ref().ok_or(Error::NotPaired)?;
        let pairing = RemotePairing {
            provider_id: paired.provider_id.clone(),
            client_id: paired.client_id.clone(),
            session_id: paired.session_id.clone(),
            transport_key: hex(&listening.keys.secret_key().to_secret_bytes()),
            provider_key: provider_key.to_hex(),
            relays: listening.relays.clone(),
            provider_relays: paired.relays.clone(),
            provider: paired.provider.clone(),
            pwc_version: paired.pwc_version.clone(),
            max_message_bytes: paired.max_message_bytes,
        };
        let provider_key = *provider_key;
        store.save(&pairing)?;
        let Listening {
            keys,
            links,
            inbound,
            seen,
            ..
        } = offer.take().ok_or(Error::ConnectionClosed)?;
        Ok(Link::start(keys, provider_key, pairing, store, (links, inbound), seen))
    }
}

#[cfg_attr(feature = "uniffi", uniffi::export(async_runtime = "tokio"))]
impl RemoteOffer {
    /// The pairing URI of REMOTE §4.1.
    pub fn uri(&self) -> String {
        self.uri.clone()
    }

    /// Waits for the Provider's answer. `USER_REJECTED` if the User refused in the wallet, `OPERATION_EXPIRED`
    /// when the URI is older than 10 minutes; the offer is then over. Called again after an answer, it
    /// returns the same answer. `ConnectionClosed` once the offer is discarded.
    pub async fn wait(&self) -> Result<RemoteAnswer, Error> {
        let mut discarded = self.discarded.subscribe();
        let mut offer = self.listening.lock().await;
        let listening = offer.as_mut().ok_or(Error::ConnectionClosed)?;
        if let Some((paired, provider_key)) = &listening.answer {
            return Ok(listening.sas(paired, provider_key));
        }
        let answer = tokio::select! {
            answer = listening.answer() => answer,
            _ = discarded.wait_for(|d| *d) => return Err(Error::ConnectionClosed),
        };
        match answer {
            Ok((paired, provider_key)) => {
                let answer = listening.sas(&paired, &provider_key);
                listening.answer = Some((paired, provider_key));
                Ok(answer)
            }
            Err(e) => {
                if let Some(listening) = offer.take() {
                    listening.links.close().await;
                }
                Err(e)
            }
        }
    }

    /// Ends the offer without a pairing: after a SAS that does not match, or when the User gave up. The
    /// transport key is deleted, and nothing was sent to the Provider.
    pub async fn discard(&self) {
        self.discarded.send_replace(true);
        if let Some(listening) = self.listening.lock().await.take() {
            listening.links.close().await;
        }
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
        unhex(v.as_str().unwrap()).unwrap()
    }

    #[test]
    fn r03_sas_vectors() {
        let vectors = vectors("remote_sas");
        assert!(!vectors.as_array().unwrap().is_empty());
        for v in vectors.as_array().unwrap() {
            let sas = sas(
                &bytes(&v["client_key"]),
                &bytes(&v["provider_key"]),
                &bytes(&v["secret"]),
            );
            assert_eq!(json!(sas), v["sas"], "{}", v["id"]);
        }
        let secret = bytes(&json!("00112233445566778899aabbccddeeff"));
        assert_eq!(sas(&[0x11; 32], &[0x22; 32], &secret), "084418");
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
                let p = part(&parts[i]).unwrap();
                assert!(p.data.len() <= PART_BYTES && p.count == 4 && p.index as usize == i);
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
            message_id: [message_id; 16],
            index,
            count,
            data: vec![index as u8; len],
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
        // fewer than 2 parts, an index outside the count
        assert!(r.add(raw(5, 0, 1, 10), now).is_none());
        assert!(r.add(raw(5, 2, 2, 10), now).is_none());
        assert!(r.messages.is_empty());
        let good =
            r#"{"pwc_part":{"message_id":"00112233445566778899aabbccddeeff","index":0,"count":2,"data":"AA=="}}"#;
        assert!(part(good.as_bytes()).is_some());
        for bad in [
            r#"{"pwc_part":{"message_id":"00112233445566778899aabbccddeeff","index":0,"count":2,"data":""}}"#,
            r#"{"pwc_part":{"message_id":"00112233445566778899AABBCCDDEEFF","index":0,"count":2,"data":"AA=="}}"#,
            r#"{"pwc_part":{"message_id":"00112233445566778899aabbccddee","index":0,"count":2,"data":"AA=="}}"#,
            r#"{"pwc_part":{"message_id":"00112233445566778899aabbccddeeff","index":-1,"count":2,"data":"AA=="}}"#,
            r#"{"pwc_part":{"message_id":"00112233445566778899aabbccddeeff","index":0,"count":2,"data":"AA==","x":1}}"#,
            r#"{"pwc_part":{"message_id":"00112233445566778899aabbccddeeff","index":0,"count":2}}"#,
        ] {
            assert!(part(bad.as_bytes()).is_none(), "{bad}");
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
    fn relay_lists() {
        let list = |relays: &[&str]| relay_list(&relays.iter().map(|r| r.to_string()).collect::<Vec<_>>());
        let two = list(&["wss://a.example.com", "wss://b.example.com/path", "wss://a.example.com"]).unwrap();
        assert_eq!(two, ["wss://a.example.com", "wss://b.example.com/path"]);
        assert!(list(&["ws://127.0.0.1:7000"]).is_ok() && list(&["ws://localhost:7000"]).is_ok());
        for bad in [
            "ws://relay.example.com",
            "https://relay.example.com",
            "wss://a.example.com b",
            "relay",
        ] {
            assert!(matches!(list(&[bad]), Err(Error::Protocol(_))), "{bad}");
        }
        let nine: Vec<String> = (0..9).map(|i| format!("wss://relay{i}.example.com")).collect();
        assert!(relay_list(&nine).is_err() && relay_list(&nine[..8]).is_ok() && relay_list(&[]).is_err());
    }
}
