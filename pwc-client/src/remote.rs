//! REMOTE v0.1.0. Start a pairing, display its URI, await the wallet, then display the SAS on this device.
//! Pass the user's comparison to `RemoteConfirmation::confirm`. Use `confirm_persisted` and `RemotePairingStore::restore` for cross-launch sessions.
mod store;
mod wire;
pub use store::RemotePairingStore;
use store::{Binding, Record};

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use nostr::event::Event;
use nostr::key::{Keys, PublicKey};
use nostr::nips::nip44;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use pwc_relay as relay;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::{broadcast, mpsc, oneshot, Notify};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{timeout, timeout_at, Instant};
use zeroize::Zeroizing;

use crate::local::{hex, random, rpc_error, valid_provider_id};
use crate::{Client, Error, ErrorCode, HelloInfo, LocalProvider, PwcError, PwcEvent};
use wire::{plaintexts, Inbox};

const PAIR_WINDOW: Duration = Duration::from_secs(600);
const RESPONSE_WINDOW: Duration = Duration::from_secs(30);

fn unavailable() -> Error {
    Error::Pwc(PwcError {
        code: ErrorCode::ProviderUnavailable,
        message: "The Provider is unavailable. Open the wallet and retry.".into(),
        details: None,
        retryable: Some(true),
    })
}

fn relays(v: &[String]) -> Result<Vec<String>, Error> {
    relay::relay_list(v).map_err(Error::Protocol)
}

// Dropping the set aborts its connection tasks, including reconnects and queued sends.
struct Connections {
    channels: Vec<mpsc::Sender<relay::Publish>>,
    _tasks: JoinSet<()>,
    ready: Arc<Notify>,
}

impl Connections {
    fn open(keys: &Keys, urls: &[String], inbound: &mpsc::Sender<Event>, listen: bool) -> Self {
        let mut tasks = JoinSet::new();
        let ready = Arc::new(Notify::new());
        let channels = urls
            .iter()
            .map(|url| {
                let (tx, rx) = relay::channel();
                tasks.spawn(relay::run(
                    url.clone(),
                    keys.clone(),
                    listen.then(|| ready.clone()),
                    rx,
                    inbound.clone(),
                ));
                tx
            })
            .collect();
        Self {
            channels,
            _tasks: tasks,
            ready,
        }
    }
}

fn text(s: &str) -> bool {
    (1..=256).contains(&s.chars().count()) && !s.chars().any(char::is_control)
}

fn id(s: &str) -> bool {
    (1..=128).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._~:-".contains(&b))
}

/// An invitation valid for at most ten minutes. Dropping it cancels pairing.
pub struct RemotePairing {
    uri: String,
    response: JoinSet<Result<RemoteConfirmation, Error>>,
}

struct Session {
    urls: Vec<String>,
    runtime: tokio::runtime::Handle,
    keys: Keys,
    listen: Connections,
    inbound: mpsc::Sender<Event>,
    events: mpsc::Receiver<Event>,
}

impl RemotePairing {
    /// Subscribes before returning a URI so the wallet's ephemeral reply can reach this Client.
    pub async fn start(name: &str, urls: &[String]) -> Result<Self, Error> {
        if !text(name) {
            return Err(Error::Protocol("invalid client name".into()));
        }
        let urls = relays(urls)?;
        let keys = Keys::generate();
        let secret = random::<16>();
        let mut uri = format!(
            "pwc-remote://{}?v=1&secret={}",
            keys.public_key().to_hex(),
            hex(&secret)
        );
        for url in &urls {
            uri.push_str(&format!("&relay={}", utf8_percent_encode(url, NON_ALPHANUMERIC)));
        }
        uri.push_str(&format!("&name={}", utf8_percent_encode(name, NON_ALPHANUMERIC)));
        let session = Session::listen(keys, urls).await?;
        let expires = Instant::now() + PAIR_WINDOW;
        let mut response = JoinSet::new();
        response.spawn(session.pair(secret, expires));
        Ok(Self { uri, response })
    }

    pub fn uri(&self) -> &str {
        &self.uri
    }

    /// Consumes this invitation on the first valid acceptance or refusal.
    pub async fn wait(mut self) -> Result<RemoteConfirmation, Error> {
        self.response
            .join_next()
            .await
            .ok_or(Error::ConnectionClosed)?
            .map_err(|e| Error::Io(e.to_string()))?
    }
}

impl Session {
    async fn listen(keys: Keys, urls: Vec<String>) -> Result<Self, Error> {
        let (inbound, events) = mpsc::channel(256);
        let listen = Connections::open(&keys, &urls, &inbound, true);
        timeout(RESPONSE_WINDOW, listen.ready.notified())
            .await
            .map_err(|_| unavailable())?;
        Ok(Session {
            urls,
            runtime: tokio::runtime::Handle::current(),
            keys,
            listen,
            inbound,
            events,
        })
    }

    async fn pair(mut self, secret: [u8; 16], expires: Instant) -> Result<RemoteConfirmation, Error> {
        let mut inbox = Inbox::default();
        let expected = hex(&secret);
        loop {
            if Instant::now() >= expires {
                return Err(Error::Timeout);
            }
            let event = timeout_at(expires, self.events.recv())
                .await
                .map_err(|_| Error::Timeout)?
                .ok_or(Error::ConnectionClosed)?;
            if Instant::now() >= expires {
                return Err(Error::Timeout);
            }
            let Some(v) = inbox.accept(&self.keys, None, &event) else {
                continue;
            };
            if v["jsonrpc"] != "2.0" || v.get("id").is_some() || v["params"]["secret"] != expected {
                continue;
            }
            if v["method"] == "remote.pairingRejected" {
                return Err(Error::Pwc(PwcError {
                    code: ErrorCode::UserRejected,
                    message: "Pairing refused".into(),
                    details: None,
                    retryable: None,
                }));
            }
            if v["method"] != "remote.paired" {
                continue;
            }
            let Ok(mut paired) = serde_json::from_value::<Paired>(v["params"].clone()) else {
                continue;
            };
            let Some(urls) = paired.validate() else { continue };
            paired.relays = urls;
            let sas = relay::sas(self.keys.public_key().as_bytes(), event.pubkey.as_bytes(), &secret);
            return Ok(RemoteConfirmation {
                pairing: self,
                peer: event.pubkey,
                paired,
                sas,
                inbox,
            });
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Paired {
    provider_id: String,
    provider: LocalProvider,
    pwc_version: String,
    max_message_bytes: u64,
    client_id: String,
    session_id: String,
    relays: Vec<String>,
}

impl Paired {
    fn validate(&self) -> Option<Vec<String>> {
        if !id(&self.client_id)
            || !id(&self.session_id)
            || !valid_provider_id(&self.provider_id)
            || !text(&self.provider.name)
            || !text(&self.provider.version)
            || self.pwc_version != "0.2.1"
            || !(1_048_576..=9_007_199_254_740_991).contains(&self.max_message_bytes)
        {
            return None;
        }
        relays(&self.relays).ok()
    }
}

/// Holds the pinned peer while the user compares the two displays. No RPC can be sent yet.
pub struct RemoteConfirmation {
    pairing: Session,
    peer: PublicKey,
    paired: Paired,
    sas: String,
    inbox: Inbox,
}

impl RemoteConfirmation {
    pub fn sas(&self) -> &str {
        &self.sas
    }

    /// On mismatch, discard the invitation and tell the user to remove it from the wallet.
    pub fn confirm(self, matches: bool) -> Result<Client, Error> {
        if !matches {
            return Err(Error::ProviderAuthFailed);
        }
        Ok(self.pairing.connect(self.peer, self.paired, self.inbox, None))
    }

    /// Confirm the displayed SAS and atomically save this pairing in an unused store.
    pub fn confirm_persisted(self, matches: bool, store: &RemotePairingStore) -> Result<Client, Error> {
        if !matches {
            return Err(Error::ProviderAuthFailed);
        }
        let binding = store.create(Record {
            transport_key: Zeroizing::new(self.pairing.keys.secret_key().to_secret_bytes()),
            provider_key: self.peer.to_hex(),
            paired: self.paired.clone(),
            client_relays: self.pairing.urls.clone(),
            pending_relays: None,
            seen: self.inbox.snapshot(),
        })?;
        Ok(self.pairing.connect(self.peer, self.paired, self.inbox, Some(binding)))
    }
}

impl Session {
    fn connect(self, peer: PublicKey, p: Paired, inbox: Inbox, binding: Option<Binding>) -> Client {
        let hello = HelloInfo {
            protocol: "pwc-remote/1".into(),
            provider_id: p.provider_id,
            provider: p.provider,
            pwc_version: p.pwc_version,
            max_frame_bytes: p.max_message_bytes,
            delegation: false,
        };
        let pairing = self;
        // A UI may confirm synchronously from a different thread.
        let _runtime = pairing.runtime.enter();
        let publish = Connections::open(&pairing.keys, &p.relays, &pairing.inbound, false);
        let (events, _) = broadcast::channel(256);
        let state = Arc::new(Mutex::new(Some(State {
            keys: pairing.keys,
            peer,
            binding,
            session_id: p.session_id.clone(),
            listen: pairing.listen,
            inbound: pairing.inbound,
            publish,
            candidate: None,
            waiting: HashMap::new(),
            events,
        })));
        let failure = Arc::new(OnceLock::new());
        let reader = tokio::spawn(read_events(state.clone(), pairing.events, inbox, failure.clone()));
        let link = RemoteLink {
            failure,
            state,
            reader,
            limit: p.max_message_bytes,
            updating: Default::default(),
        };
        Client::from_remote(link, hello, p.client_id, p.session_id)
    }
}

type Shared = Arc<Mutex<Option<State>>>;
struct State {
    binding: Option<Binding>,
    session_id: String,
    keys: Keys,
    peer: PublicKey,
    inbound: mpsc::Sender<Event>,
    listen: Connections,
    publish: Connections,
    candidate: Option<Connections>,
    waiting: HashMap<String, Pending>,
    events: broadcast::Sender<PwcEvent>,
}

impl State {
    fn save(&mut self, inbox: &Inbox) -> Result<(), Error> {
        if let Some(binding) = &mut self.binding {
            binding.record.seen = inbox.snapshot();
            binding.save()?;
        }
        Ok(())
    }

    fn delete(&self) -> Result<(), Error> {
        self.binding.as_ref().map_or(Ok(()), Binding::delete)
    }
}

struct Pending {
    deadline: Instant,
    reply: oneshot::Sender<Result<Value, Error>>,
    action: Action,
}

enum Action {
    Request,
    Update(Vec<String>),
    Unpair,
}

async fn read_events(
    shared: Shared,
    mut inbound: mpsc::Receiver<Event>,
    mut inbox: Inbox,
    failure: Arc<OnceLock<Error>>,
) {
    let mut cleanup = tokio::time::interval(Duration::from_secs(1));
    loop {
        let event = tokio::select! {
            event = inbound.recv() => match event { Some(event) => event, None => break },
            _ = cleanup.tick() => {
                let now = Instant::now();
                inbox.expire(now);
                if let Some(s) = shared.lock().unwrap().as_mut() {
                    s.waiting.retain(|_, p| !p.reply.is_closed() || now < p.deadline + Duration::from_secs(600));
                }
                continue;
            }
        };
        let mut guard = shared.lock().unwrap();
        let Some(s) = guard.as_mut() else { break };
        let Some(v) = inbox.accept(&s.keys, Some(s.peer), &event) else {
            continue;
        };
        if v["jsonrpc"] != "2.0" {
            continue;
        }
        if let Some(id) = v.get("id") {
            if v.get("method").is_some() || v.get("result").is_some() == v.get("error").is_some() {
                continue;
            }
            let Some(pending) = id.as_str().and_then(|id| s.waiting.remove(id)) else {
                continue;
            };
            if matches!(pending.action, Action::Unpair) && v["result"]["unpaired"] == true {
                let removed = s.delete();
                if let Err(e) = &removed {
                    let _ = failure.set(e.clone());
                }
                guard.take();
                let _ = pending.reply.send(removed.map(|()| v["result"].clone()));
                break;
            }
            let result = match v.get("result") {
                None => {
                    if matches!(pending.action, Action::Update(_)) {
                        s.candidate.take();
                        if let Some(b) = &mut s.binding {
                            b.record.pending_relays = None;
                        }
                    }
                    Err(rpc_error(&v["error"]))
                }
                Some(r) => match pending.action {
                    Action::Update(urls) if r == &json!({}) => {
                        if let Some(listen) = s.candidate.take() {
                            s.listen = listen;
                        }
                        if let Some(b) = &mut s.binding {
                            b.record.client_relays = urls;
                            b.record.pending_relays = None;
                        }
                        Ok(r.clone())
                    }
                    Action::Request => Ok(r.clone()),
                    _ => Err(Error::Protocol("invalid remote method result".into())),
                },
            };
            if let Err(e) = s.save(&inbox) {
                let _ = failure.set(e.clone());
                guard.take();
                let _ = pending.reply.send(Err(e));
                break;
            }
            let _ = pending.reply.send(result);
        } else {
            if v["method"] == "remote.relaysChanged" {
                if let Ok(urls) = parse_relays(&v["params"]) {
                    s.publish = Connections::open(&s.keys, &urls, &s.inbound, false);
                    if let Some(b) = &mut s.binding {
                        b.record.paired.relays = urls;
                    }
                }
            }
            let event = (v["method"] == "pwc.event")
                .then(|| serde_json::from_value::<PwcEvent>(v["params"].clone()).ok())
                .flatten();
            if let Some(expired) = event
                .as_ref()
                .filter(|e| e.event_type == "session.expired" && e.payload["session_id"] == s.session_id)
            {
                // Deliver expiry even if the filesystem reports an error. The wallet has revoked the key.
                if let Err(e) = s.delete() {
                    let _ = failure.set(e);
                }
                let _ = s.events.send(expired.clone());
                guard.take();
                break;
            }
            if let Err(e) = s.save(&inbox) {
                let _ = failure.set(e);
                guard.take();
                break;
            }
            if let Some(event) = event {
                let _ = s.events.send(event);
            }
        }
    }
}

fn parse_relays(params: &Value) -> Result<Vec<String>, Error> {
    let urls: Vec<String> =
        serde_json::from_value(params["relays"].clone()).map_err(|e| Error::Protocol(e.to_string()))?;
    relays(&urls)
}

pub(crate) struct RemoteLink {
    failure: Arc<OnceLock<Error>>,
    state: Shared,
    reader: JoinHandle<()>,
    limit: u64,
    updating: tokio::sync::Mutex<()>,
}

impl Drop for RemoteLink {
    fn drop(&mut self) {
        self.close();
    }
}

// Also removes a pending entry when the application cancels a request.
struct Registration<'a>(&'a Shared, String);
impl Drop for Registration<'_> {
    fn drop(&mut self) {
        if let Some(s) = self.0.lock().unwrap().as_mut() {
            // The wallet may already have revoked this key. Process its authenticated
            // acknowledgement even if the application cancelled its waiting future.
            if !s
                .waiting
                .get(&self.1)
                .is_some_and(|p| matches!(p.action, Action::Unpair))
            {
                s.waiting.remove(&self.1);
            }
        }
    }
}

impl RemoteLink {
    fn closed(&self) -> Error {
        self.failure.get().cloned().unwrap_or(Error::ConnectionClosed)
    }

    pub(crate) fn close(&self) {
        self.state.lock().unwrap().take();
        self.reader.abort();
    }
    pub(crate) fn subscribe(&self) -> broadcast::Receiver<PwcEvent> {
        self.state
            .lock()
            .unwrap()
            .as_ref()
            .map_or_else(|| broadcast::channel(1).1, |s| s.events.subscribe())
    }

    pub(crate) async fn request(&self, method: &str, params: Value) -> Result<Value, Error> {
        let deadline = Instant::now() + RESPONSE_WINDOW;
        timeout_at(deadline, self.rpc(method, params, deadline))
            .await
            .map_err(|_| unavailable())?
    }

    async fn rpc(&self, method: &str, params: Value, deadline: Instant) -> Result<Value, Error> {
        if !params.is_object() {
            return Err(Error::Protocol("params must be an object".into()));
        }
        // Fresh across process restarts so delayed responses cannot satisfy new calls.
        let id = hex(&random::<16>());
        let message = serde_json::to_vec(&json!({"jsonrpc":"2.0", "id":id, "method":method, "params":params})).unwrap();
        if message.len() as u64 > self.limit {
            return Err(Error::FrameTooLarge);
        }
        let _update;
        let action = match method {
            "remote.updateRelays" => {
                _update = self.updating.lock().await;
                let urls = parse_relays(&params)?;
                let listen = {
                    let guard = self.state.lock().unwrap();
                    let s = guard.as_ref().ok_or_else(|| self.closed())?;
                    Connections::open(&s.keys, &urls, &s.inbound, true)
                };
                listen.ready.notified().await;
                let mut guard = self.state.lock().unwrap();
                let s = guard.as_mut().ok_or_else(|| self.closed())?;
                if let Some(binding) = &mut s.binding {
                    // The wallet can switch before the acknowledgement reaches us.
                    binding.record.pending_relays = Some(urls.clone());
                    binding.save()?;
                }
                s.candidate = Some(listen);
                Action::Update(urls)
            }
            "remote.unpair" => Action::Unpair,
            _ => Action::Request,
        };
        let (reply, mut rx) = oneshot::channel();
        let (channels, keys, peer) = {
            let mut guard = self.state.lock().unwrap();
            let s = guard.as_mut().ok_or_else(|| self.closed())?;
            s.waiting.insert(
                id.clone(),
                Pending {
                    reply,
                    action,
                    deadline,
                },
            );
            (s.publish.channels.clone(), s.keys.clone(), s.peer)
        };
        let _registration = Registration(&self.state, id);
        let mut events = Vec::new();
        for plain in plaintexts(message) {
            let content = nip44::encrypt(keys.secret_key(), &peer, plain, nip44::Version::V2)
                .map_err(|e| Error::Protocol(e.to_string()))?;
            let signed = relay::sign(&keys, peer, &content);
            events.push((content, signed, Arc::new(AtomicBool::new(false))));
        }
        let events = Arc::new(events);
        let mut sends = JoinSet::new();
        for channel in channels {
            let events = events.clone();
            sends.spawn(async move {
                for (content, signed, taken) in events.iter() {
                    if channel
                        .send(relay::Publish {
                            content: content.clone(),
                            signed: signed.clone(),
                            deadline: Some(deadline),
                            taken: taken.clone(),
                            recipient: peer,
                            accepted: None,
                        })
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            });
        }
        tokio::select! {
            result = &mut rx => result.unwrap_or_else(|_| Err(self.closed())),
            _ = async {while sends.join_next().await.is_some() {}} => rx.await.unwrap_or_else(|_| Err(self.closed()))
        }
    }
}
