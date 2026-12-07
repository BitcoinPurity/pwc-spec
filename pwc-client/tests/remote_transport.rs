//! TASK-CLIENT-007: the Client side of REMOTE v0.1.0 against a scripted Provider, through the relay of the
//! Provider's tests.

mod common;

use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::fixtures as fx;
use common::remote::{now, Relay, RemoteClient};
use nostr::event::{EventBuilder, FinalizeEvent, Kind, Tag};
use nostr::key::{Keys, PublicKey};
use nostr::nips::nip44;
use pwc_client::*;
use serde_json::{json, Value};

const PROVIDER_ID: &str = "puritywallet";
const SHORT: Duration = Duration::from_millis(300);

/// A pairing store written by the application.
#[derive(Default)]
struct MemoryStore {
    pairings: Mutex<HashMap<String, RemotePairing>>,
}

impl MemoryStore {
    fn get(&self) -> Option<RemotePairing> {
        self.pairings.lock().unwrap().get(PROVIDER_ID).cloned()
    }
}

impl RemotePairingStore for MemoryStore {
    fn load(&self, provider_id: &str) -> Result<Option<RemotePairing>, Error> {
        Ok(self.pairings.lock().unwrap().get(provider_id).cloned())
    }

    fn save(&self, pairing: &RemotePairing) -> Result<(), Error> {
        let mut pairings = self.pairings.lock().unwrap();
        pairings.insert(pairing.provider_id.clone(), pairing.clone());
        Ok(())
    }

    fn delete(&self, provider_id: &str) -> Result<(), Error> {
        self.pairings.lock().unwrap().remove(provider_id);
        Ok(())
    }
}

/// What a wallet reads from a pairing URI (REMOTE §4.1).
struct Scanned {
    client_key: String,
    version: String,
    secret: String,
    relays: Vec<String>,
    name: String,
}

fn scan(uri: &str) -> Scanned {
    let (client_key, query) = uri.strip_prefix("pwc-remote://").unwrap().split_once('?').unwrap();
    let mut s = Scanned {
        client_key: client_key.into(),
        version: String::new(),
        secret: String::new(),
        relays: Vec::new(),
        name: String::new(),
    };
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap();
        assert!(
            v.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._~%".contains(&b)),
            "{v}"
        );
        let v = percent_encoding::percent_decode_str(v)
            .decode_utf8()
            .unwrap()
            .into_owned();
        match k {
            "v" => s.version = v,
            "secret" => s.secret = v,
            "relay" => s.relays.push(v),
            "name" => s.name = v,
            other => panic!("unexpected parameter {other}"),
        }
    }
    s
}

/// A scripted Provider: the REMOTE Client of the Provider's tests in the other role. It listens on its own
/// relays, takes the Client of this library as its peer, and checks every event and plaintext it receives
/// against the REMOTE schema.
struct Wallet {
    peer: RemoteClient,
}

impl Wallet {
    async fn new(relays: &[&Relay]) -> Wallet {
        Wallet {
            peer: RemoteClient::new(relays).await,
        }
    }

    /// Takes the Client of `uri` as the peer.
    fn scan(&mut self, uri: &str) -> Scanned {
        let s = scan(uri);
        self.peer.provider_key = Some(PublicKey::from_hex(&s.client_key).unwrap());
        self.peer.provider_relays = s.relays.clone();
        s
    }

    fn key(&self) -> String {
        self.peer.keys.public_key().to_hex()
    }

    fn sas(&self, s: &Scanned) -> String {
        let secret: [u8; 16] = bitcoin::hex::FromHex::from_hex(&s.secret).unwrap();
        pwc_provider::remote::sas(
            self.peer.provider_key.unwrap().as_bytes(),
            self.peer.keys.public_key().as_bytes(),
            &secret,
        )
    }

    fn paired(&self, secret: &str) -> String {
        json!({"jsonrpc": "2.0", "method": "remote.paired", "params": {
            "secret": secret,
            "client_id": "cl-remote-1",
            "session_id": "ss-remote-1",
            "pwc_version": "0.2.1",
            "provider_id": PROVIDER_ID,
            "provider": {"name": "Purity Wallet", "version": "1.2.3"},
            "relays": self.peer.relays,
            "max_message_bytes": 1_048_576,
        }})
        .to_string()
    }

    async fn send(&mut self, plaintext: &str) {
        self.peer.send_plain(plaintext).await;
    }

    async fn notify(&mut self, method: &str, params: Value) {
        self.send(&json!({"jsonrpc": "2.0", "method": method, "params": params}).to_string())
            .await;
    }

    /// The next request of the Client.
    async fn request(&mut self) -> Value {
        let v = self.peer.recv().await;
        assert!(v["id"].is_i64() && v["method"].is_string(), "{v}");
        v
    }

    async fn answer(&mut self, request: &Value, result: Value) {
        self.send(&json!({"jsonrpc": "2.0", "id": request["id"], "result": result}).to_string())
            .await;
    }

    async fn fail(&mut self, request: &Value, code: &str) {
        let data = json!({"code": code, "message": "scripted"});
        let error = json!({"code": 1000, "message": "scripted", "data": data});
        self.send(&json!({"jsonrpc": "2.0", "id": request["id"], "error": error}).to_string())
            .await;
    }

    /// Takes the next request, which must be `method`, and answers it with `result`.
    async fn serve(&mut self, method: &str, result: Value) -> Value {
        let request = self.request().await;
        assert_eq!(request["method"], method, "{request}");
        self.answer(&request, result).await;
        request
    }
}

struct Paired {
    wallet: Wallet,
    client: Client,
    store: Arc<MemoryStore>,
}

/// Pairs a Client that listens on `own` with a scripted Provider that listens on `of_wallet`.
async fn pair_on(own: &[&Relay], of_wallet: &[&Relay]) -> Paired {
    let offer = RemoteOffer::open("Example Trader", own.iter().map(|r| r.url.clone()).collect())
        .await
        .unwrap();
    let mut wallet = Wallet::new(of_wallet).await;
    let s = wallet.scan(&offer.uri());
    wallet.send(&wallet.paired(&s.secret)).await;
    assert_eq!(offer.wait().await.unwrap().sas, wallet.sas(&s));
    let store = Arc::new(MemoryStore::default());
    let client = offer.confirm(store.clone()).await.unwrap();
    Paired { wallet, client, store }
}

async fn pair(relay: &Relay) -> Paired {
    pair_on(&[relay], &[relay]).await
}

/// Runs `call` while the scripted Provider answers `method` with `result`.
async fn served<T>(wallet: &mut Wallet, method: &str, result: Value, call: impl std::future::Future<Output = T>) -> T {
    tokio::join!(call, wallet.serve(method, result)).0
}

fn code<T: std::fmt::Debug>(result: Result<T, Error>) -> ErrorCode {
    match result {
        Err(Error::Pwc(e)) => e.code,
        other => panic!("expected a PwcError, got {other:?}"),
    }
}

fn is_lower_hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[tokio::test]
async fn the_offer_gives_a_pairing_uri_of_remote_4_1() {
    let (a, b) = (Relay::start().await, Relay::start().await);
    let relays = vec![a.url.clone(), b.url.clone(), a.url.clone()];
    let offer = RemoteOffer::open("Example Trader & Co+", relays.clone()).await.unwrap();
    let s = scan(&offer.uri());
    assert!(
        is_lower_hex(&s.client_key, 64) && is_lower_hex(&s.secret, 32),
        "{}",
        offer.uri()
    );
    assert_eq!(s.version, "1");
    assert_eq!(s.relays, [a.url.clone(), b.url.clone()]);
    assert_eq!(s.name, "Example Trader & Co+");
    assert_eq!(offer.uri(), offer.uri());

    // R-15: every offer has a new key and a new secret
    let other = scan(&RemoteOffer::open("Example Trader", relays).await.unwrap().uri());
    assert_ne!(other.client_key, s.client_key);
    assert_ne!(other.secret, s.secret);

    let too_many: Vec<String> = (0..9).map(|i| format!("wss://relay{i}.example.com")).collect();
    for (name, relays) in [
        ("Example", vec![]),
        ("Example", vec!["ws://relay.example.com".to_string()]),
        ("Example", vec!["https://relay.example.com".to_string()]),
        ("Example", too_many),
        ("", vec![a.url.clone()]),
        ("Two\nlines", vec![a.url.clone()]),
    ] {
        let refused = RemoteOffer::open(name, relays.clone()).await;
        assert!(matches!(refused, Err(Error::Protocol(_))), "{name:?} {relays:?}");
    }
}

#[tokio::test]
async fn an_offer_needs_a_relay_that_answers() {
    let start = Instant::now();
    let refused = RemoteOffer::open("Example", vec!["ws://127.0.0.1:1".into()]).await;
    assert!(matches!(refused, Err(Error::Io(_))));
    assert!(start.elapsed() >= Duration::from_secs(9), "{:?}", start.elapsed());
}

#[tokio::test]
async fn r01_a_response_with_another_secret_is_ignored() {
    let relay = Relay::start().await;
    let offer = RemoteOffer::open("Example Trader", vec![relay.url.clone()])
        .await
        .unwrap();
    let mut wallet = Wallet::new(&[&relay]).await;
    let s = wallet.scan(&offer.uri());
    let store = Arc::new(MemoryStore::default());

    wallet.send(&wallet.paired(&"0".repeat(32))).await;
    assert!(tokio::time::timeout(SHORT, offer.wait()).await.is_err());
    assert_eq!(offer.confirm(store.clone()).await.err(), Some(Error::NotPaired));

    wallet.send(&wallet.paired(&s.secret)).await;
    let answer = offer.wait().await.unwrap();
    assert_eq!(answer.sas, wallet.sas(&s));
    assert!(answer.sas.len() == 6 && answer.sas.bytes().all(|b| b.is_ascii_digit()));
    assert_eq!(answer.provider_id, PROVIDER_ID);
    assert_eq!(answer.provider.name, "Purity Wallet");
    assert_eq!(answer.provider.version, "1.2.3");
    assert_eq!(answer.pwc_version, "0.2.1");
    assert!(
        store.get().is_none(),
        "nothing is kept before the User confirmed the SAS"
    );
}

#[tokio::test]
async fn r02_only_the_first_remote_paired_is_accepted() {
    let (own, of_first, of_second) = (Relay::start().await, Relay::start().await, Relay::start().await);
    let offer = RemoteOffer::open("Example Trader", vec![own.url.clone()])
        .await
        .unwrap();
    let mut first = Wallet::new(&[&of_first]).await;
    let mut second = Wallet::new(&[&of_second]).await;
    let s = first.scan(&offer.uri());
    second.scan(&offer.uri());
    first.send(&first.paired(&s.secret)).await;
    assert_eq!(offer.wait().await.unwrap().sas, first.sas(&s));
    second.send(&second.paired(&s.secret)).await;
    tokio::time::sleep(SHORT).await;
    assert_eq!(
        offer.wait().await.unwrap().sas,
        first.sas(&s),
        "the answer does not change"
    );

    let store = Arc::new(MemoryStore::default());
    let client = offer.confirm(store.clone()).await.unwrap();
    let pairing = store.get().unwrap();
    assert_eq!(pairing.provider_key, first.key());
    assert_eq!(pairing.provider_relays, [of_first.url.as_str()]);

    let call = tokio::spawn(async move { client.request("remote.ping", json!({})).await });
    let request = first.request().await;
    assert!(
        of_second.events().is_empty(),
        "nothing goes to the relays of the second answer"
    );
    // an answer from the key that was not pinned
    second.answer(&request, json!({"from": "second"})).await;
    tokio::time::sleep(SHORT).await;
    assert!(!call.is_finished());
    first.answer(&request, json!({"from": "first"})).await;
    assert_eq!(call.await.unwrap().unwrap(), json!({"from": "first"}));
}

#[tokio::test]
async fn a_refused_pairing_ends_the_offer_with_user_rejected() {
    let relay = Relay::start().await;
    let offer = RemoteOffer::open("Example Trader", vec![relay.url.clone()])
        .await
        .unwrap();
    let mut wallet = Wallet::new(&[&relay]).await;
    let s = wallet.scan(&offer.uri());
    wallet
        .notify("remote.pairingRejected", json!({"secret": "0".repeat(32)}))
        .await;
    assert!(tokio::time::timeout(SHORT, offer.wait()).await.is_err());
    wallet
        .notify("remote.pairingRejected", json!({"secret": s.secret}))
        .await;
    assert_eq!(code(offer.wait().await), ErrorCode::UserRejected);

    // the offer is over: a later answer is not taken
    wallet.send(&wallet.paired(&s.secret)).await;
    tokio::time::sleep(SHORT).await;
    assert_eq!(offer.wait().await.err(), Some(Error::ConnectionClosed));
    let store = Arc::new(MemoryStore::default());
    assert_eq!(offer.confirm(store.clone()).await.err(), Some(Error::ConnectionClosed));
    assert!(store.get().is_none());
}

#[tokio::test]
async fn r04_a_discarded_pairing_sends_nothing() {
    let (own, of_wallet) = (Relay::start().await, Relay::start().await);
    let offer = RemoteOffer::open("Example Trader", vec![own.url.clone()])
        .await
        .unwrap();
    let mut wallet = Wallet::new(&[&of_wallet]).await;
    let s = wallet.scan(&offer.uri());
    wallet.send(&wallet.paired(&s.secret)).await;
    assert_ne!(
        offer.wait().await.unwrap().sas,
        "000000",
        "the User compares, and the digits differ"
    );

    offer.discard().await;
    let store = Arc::new(MemoryStore::default());
    assert_eq!(offer.confirm(store.clone()).await.err(), Some(Error::ConnectionClosed));
    assert!(store.get().is_none());
    tokio::time::sleep(SHORT).await;
    assert!(of_wallet.events().is_empty(), "the Client sent an event");
    assert_eq!(own.events().len(), 1, "only remote.paired passed the Client's relay");
}

#[tokio::test]
async fn discard_ends_a_wait_in_progress() {
    let relay = Relay::start().await;
    let offer = Arc::new(
        RemoteOffer::open("Example Trader", vec![relay.url.clone()])
            .await
            .unwrap(),
    );
    let waiting = tokio::spawn({
        let offer = offer.clone();
        async move { offer.wait().await }
    });
    tokio::time::sleep(SHORT).await;

    tokio::time::timeout(Duration::from_secs(8), offer.discard())
        .await
        .expect("discard waited for the wait");
    assert_eq!(waiting.await.unwrap().err(), Some(Error::ConnectionClosed));
    assert_eq!(offer.wait().await.err(), Some(Error::ConnectionClosed));
}

#[tokio::test]
async fn r16_an_offer_older_than_10_minutes_takes_no_answer() {
    let relay = Relay::start().await;
    let offer = RemoteOffer::open("Example Trader", vec![relay.url.clone()])
        .await
        .unwrap();
    let mut wallet = Wallet::new(&[&relay]).await;
    let s = wallet.scan(&offer.uri());
    assert!(tokio::time::timeout(SHORT, offer.wait()).await.is_err());

    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(601)).await;
    tokio::time::resume();
    wallet.send(&wallet.paired(&s.secret)).await;
    assert_eq!(code(offer.wait().await), ErrorCode::OperationExpired);
    let store = Arc::new(MemoryStore::default());
    assert_eq!(offer.confirm(store.clone()).await.err(), Some(Error::ConnectionClosed));
    assert!(store.get().is_none());
}

#[tokio::test]
async fn confirm_saves_the_pairing_and_requests_reach_the_provider() {
    let relay = Relay::start().await;
    let Paired {
        mut wallet,
        client,
        store,
    } = pair(&relay).await;

    let pairing = store.get().unwrap();
    assert_eq!(pairing.provider_id, PROVIDER_ID);
    assert_eq!(
        (pairing.client_id.as_str(), pairing.session_id.as_str()),
        ("cl-remote-1", "ss-remote-1")
    );
    assert_eq!(pairing.provider_key, wallet.key());
    assert_eq!(pairing.relays, [relay.url.as_str()]);
    assert_eq!(pairing.provider_relays, [relay.url.as_str()]);
    assert_eq!(pairing.max_message_bytes, 1_048_576);
    assert!(is_lower_hex(&pairing.transport_key, 64));
    let public = Keys::parse(&pairing.transport_key).unwrap().public_key();
    assert_eq!(Some(public), wallet.peer.provider_key, "the key of the URI");
    let shown = format!("{pairing:?}");
    assert!(
        shown.contains("cl-remote-1") && !shown.contains(&pairing.transport_key),
        "{shown}"
    );

    assert_eq!(
        (client.client_id().as_str(), client.session_id().as_str()),
        ("cl-remote-1", "ss-remote-1")
    );
    let hello = client.hello();
    assert_eq!(
        (hello.protocol.as_str(), hello.provider_id.as_str()),
        ("pwc-remote/1", PROVIDER_ID)
    );
    assert_eq!(
        (hello.pwc_version.as_str(), hello.max_frame_bytes),
        ("0.2.1", 1_048_576)
    );
    assert_eq!(hello.provider.name, "Purity Wallet");

    // a typed Core method: the request, and the parsed result
    let (session, request) = tokio::join!(
        client.get_session_info(),
        wallet.serve("session.getInfo", fx::session_info())
    );
    assert_eq!(request["params"], json!({}));
    assert_eq!(request["jsonrpc"], "2.0");
    assert_eq!(json!(session.unwrap()), fx::session_info());

    // overlapping requests answered in reverse order each get their own answer
    let (a, b, _) = tokio::join!(
        client.request("vendor.com.example.echo", json!({"n": 1})),
        client.request("vendor.com.example.echo", json!({"n": 2})),
        async {
            let (first, second) = (wallet.request().await, wallet.request().await);
            assert_ne!(first["id"], second["id"]);
            wallet.answer(&second, second["params"].clone()).await;
            wallet.answer(&first, first["params"].clone()).await;
        }
    );
    assert_eq!((a.unwrap(), b.unwrap()), (json!({"n": 1}), json!({"n": 2})));

    // errors as over LOCAL (LOCAL §4.3)
    let (failed, _) = tokio::join!(client.list_wallets(), async {
        let request = wallet.request().await;
        wallet.fail(&request, "PERMISSION_REQUIRED").await;
    });
    assert_eq!(code(failed), ErrorCode::PermissionRequired);
    let (failed, _) = tokio::join!(client.request("remote.ping", json!({})), async {
        let request = wallet.request().await;
        let error = json!({"code": -32600, "message": "Invalid Request"});
        wallet
            .send(&json!({"jsonrpc": "2.0", "id": request["id"], "error": error}).to_string())
            .await;
    });
    assert_eq!(
        failed,
        Err(Error::Rpc {
            code: -32600,
            message: "Invalid Request".into()
        })
    );
    assert!(matches!(
        client.request("remote.ping", json!([])).await,
        Err(Error::Protocol(_))
    ));

    served(&mut wallet, "remote.ping", json!({}), client.ping())
        .await
        .unwrap();
}

/// Publishes `event`, which the Client must drop: the request `call` stays unanswered.
async fn dropped(wallet: &mut Wallet, event: Value, call: &tokio::task::JoinHandle<Result<Value, Error>>) {
    wallet.peer.publish(&event).await;
    tokio::time::sleep(SHORT).await;
    assert!(!call.is_finished(), "the Client took {event}");
}

#[tokio::test]
async fn r05_r06_r07_events_that_fail_the_checks_are_dropped() {
    let relay = Relay::start().await;
    let Paired { mut wallet, client, .. } = pair(&relay).await;
    let call = tokio::spawn(async move { client.request("remote.ping", json!({})).await });
    let request = wallet.request().await;
    let answer = |from: &str| json!({"jsonrpc": "2.0", "id": request["id"], "result": {"from": from}}).to_string();
    let json_of = |e: &nostr::event::Event| serde_json::to_value(e).unwrap();
    let client_key = wallet.peer.provider_key.unwrap();
    let keys = wallet.peer.keys.clone();

    // R-05: signed by a key other than the pinned one
    let other = Keys::generate();
    let e = RemoteClient::event_from(&other, &client_key, &answer("other"), now());
    dropped(&mut wallet, json_of(&e), &call).await;

    // R-06: an invalid signature, and an id that is not the hash of the event
    let good = json_of(&wallet.peer.event(&answer("sig")));
    let mut bad = good.clone();
    let sig = bad["sig"].as_str().unwrap().to_string();
    let flipped = if sig.starts_with('0') { "1" } else { "0" };
    bad["sig"] = json!(format!("{flipped}{}", &sig[1..]));
    dropped(&mut wallet, bad, &call).await;
    let mut bad = json_of(&wallet.peer.event(&answer("id")));
    bad["id"] = good["id"].clone();
    dropped(&mut wallet, bad, &call).await;

    // §5.1, §5.4: the kind, and one `p` tag with the Client's key. A relay delivers an event with two tags.
    let content = nip44::encrypt(keys.secret_key(), &client_key, answer("tags"), nip44::Version::V2).unwrap();
    let build = |kind: u16, tags: Vec<Tag>| {
        json_of(
            &EventBuilder::new(Kind::Custom(kind), content.clone())
                .tags(tags)
                .finalize(&keys)
                .unwrap(),
        )
    };
    let p = Tag::public_key(client_key);
    dropped(
        &mut wallet,
        build(27180, vec![p.clone(), Tag::public_key(other.public_key())]),
        &call,
    )
    .await;

    // §5.3: content that does not decrypt
    let e = EventBuilder::new(Kind::Custom(27180), "AgAAAA==")
        .tag(p)
        .finalize(&keys)
        .unwrap();
    dropped(&mut wallet, json_of(&e), &call).await;

    // R-07: outside the time window
    for created_at in [now() - 301, now() + 305] {
        let e = RemoteClient::event_from(&keys, &client_key, &answer("late"), created_at);
        dropped(&mut wallet, json_of(&e), &call).await;
    }
    let e = RemoteClient::event_from(&keys, &client_key, &answer("in-time"), now() - 290);
    wallet.peer.publish(&json_of(&e)).await;
    assert_eq!(call.await.unwrap().unwrap(), json!({"from": "in-time"}));
}

#[tokio::test]
async fn r08_an_event_delivered_twice_is_processed_once() {
    let (a, b) = (Relay::start().await, Relay::start().await);
    let Paired { mut wallet, client, .. } = pair_on(&[&a, &b], &[&a]).await;
    let events = client.subscribe_events();
    let notification =
        |id: &str| json!({"jsonrpc": "2.0", "method": "pwc.event", "params": fx::event(id, "completed")}).to_string();

    // through both relays of the Client, and a replay
    let e = serde_json::to_value(wallet.peer.event(&notification("op-1"))).unwrap();
    wallet.peer.publish(&e).await;
    wallet.peer.publish(&e).await;
    wallet.send(&notification("op-2")).await;
    assert_eq!(events.next().await.unwrap().operation_id.as_deref(), Some("op-1"));
    assert_eq!(events.next().await.unwrap().operation_id.as_deref(), Some("op-2"));
    assert!(tokio::time::timeout(SHORT, events.next()).await.is_err());
    assert_eq!(a.events().iter().filter(|x| x["id"] == e["id"]).count(), 2);
    assert_eq!(b.events().iter().filter(|x| x["id"] == e["id"]).count(), 2);
}

#[tokio::test]
async fn r09_large_messages_travel_in_parts() {
    let relay = Relay::start().await;
    let Paired { mut wallet, client, .. } = pair(&relay).await;

    // a request of 20,000 bytes goes out as 4 parts; the answer comes back in parts, the last first
    let text = "x".repeat(19_900);
    let call = tokio::spawn({
        let (client, text) = (client.clone(), text.clone());
        async move { client.request("vendor.com.example.echo", json!({"text": text})).await }
    });
    let request = wallet.request().await;
    assert_eq!(request["params"]["text"], json!(text));
    assert_eq!(wallet.peer.last_parts, 4);
    let answer = json!({"jsonrpc": "2.0", "id": request["id"], "result": request["params"]}).to_string();
    let parts = wallet.peer.split(&answer);
    assert_eq!(parts.len(), 4);
    for part in parts.iter().rev() {
        let e = serde_json::to_value(wallet.peer.event(part)).unwrap();
        wallet.peer.publish(&e).await;
    }
    assert_eq!(call.await.unwrap().unwrap(), json!({"text": text}));

    // above the Provider's max_message_bytes: refused here
    let before = relay.events().len();
    let huge = client
        .request("vendor.com.example.echo", json!({"text": "x".repeat(1_048_576)}))
        .await;
    assert_eq!(huge, Err(Error::FrameTooLarge));
    assert_eq!(relay.events().len(), before);
}

#[tokio::test]
async fn r13_no_response_within_30_seconds_is_provider_unavailable() {
    let relay = Relay::start().await;
    let Paired { mut wallet, client, .. } = pair(&relay).await;
    let call = tokio::spawn({
        let client = client.clone();
        async move { client.get_session_info().await }
    });
    let lost = wallet.request().await;
    tokio::time::sleep(SHORT).await;
    assert!(!call.is_finished());

    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(31)).await;
    tokio::time::resume();
    match call.await.unwrap() {
        Err(Error::Pwc(e)) => {
            assert_eq!(e.code, ErrorCode::ProviderUnavailable);
            assert_eq!(e.retryable, Some(true));
        }
        other => panic!("{other:?}"),
    }

    // the answer that comes too late is ignored, and the Client goes on
    wallet.answer(&lost, fx::session_info()).await;
    served(&mut wallet, "remote.ping", json!({}), client.ping())
        .await
        .unwrap();
}

#[tokio::test]
async fn r17_relays_changed_moves_the_requests_to_the_new_relays() {
    let (own, old, new) = (Relay::start().await, Relay::start().await, Relay::start().await);
    let Paired {
        mut wallet,
        client,
        store,
    } = pair_on(&[&own], &[&old]).await;
    served(&mut wallet, "remote.ping", json!({}), client.ping())
        .await
        .unwrap();
    assert_eq!((old.events().len(), new.events().len()), (1, 0));

    // a list that is not one of `wss:` URLs changes nothing
    for bad in [
        json!([]),
        json!(["https://relay.example.com"]),
        json!("wss://relay.example.com"),
    ] {
        wallet.notify("remote.relaysChanged", json!({"relays": bad})).await;
    }
    served(&mut wallet, "remote.ping", json!({}), client.ping())
        .await
        .unwrap();
    assert_eq!((old.events().len(), new.events().len()), (2, 0));

    wallet.peer.listen(&new.url).await;
    wallet
        .notify("remote.relaysChanged", json!({"relays": [new.url]}))
        .await;
    let deadline = Instant::now() + Duration::from_secs(5);
    while store.get().unwrap().provider_relays != [new.url.as_str()] {
        assert!(Instant::now() < deadline, "the stored pairing keeps the old relays");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    served(&mut wallet, "remote.ping", json!({}), client.ping())
        .await
        .unwrap();
    assert_eq!((old.events().len(), new.events().len()), (2, 1));
}

#[tokio::test]
async fn update_relays_moves_the_client_to_new_relays() {
    let (first, second, of_wallet) = (Relay::start().await, Relay::start().await, Relay::start().await);
    let Paired {
        mut wallet,
        client,
        store,
    } = pair_on(&[&first], &[&of_wallet]).await;
    let events = client.subscribe_events();

    // a list the library does not accept: nothing is sent
    let sent = of_wallet.events().len();
    assert!(matches!(client.update_relays(vec![]).await, Err(Error::Protocol(_))));
    assert!(matches!(
        client.update_relays(vec!["ws://relay.example.com".into()]).await,
        Err(Error::Protocol(_))
    ));
    assert_eq!(of_wallet.events().len(), sent);

    // the Provider refuses: the Client stays on its relays
    let (refused, _) = tokio::join!(client.update_relays(vec![second.url.clone()]), async {
        let request = wallet.request().await;
        assert_eq!(request["method"], "remote.updateRelays");
        wallet.fail(&request, "INVALID_ARGUMENT").await;
    });
    assert_eq!(code(refused), ErrorCode::InvalidArgument);
    assert_eq!(store.get().unwrap().relays, [first.url.as_str()]);
    served(&mut wallet, "remote.ping", json!({}), client.ping())
        .await
        .unwrap();

    // the Provider answers on the new relays (as pwc-provider does)
    let (updated, _) = tokio::join!(client.update_relays(vec![second.url.clone()]), async {
        let request = wallet.request().await;
        assert_eq!(request["method"], "remote.updateRelays");
        assert_eq!(request["params"], json!({"relays": [second.url]}));
        wallet.peer.provider_relays = vec![second.url.clone()];
        wallet.answer(&request, json!({})).await;
    });
    updated.unwrap();
    assert_eq!(store.get().unwrap().relays, [second.url.as_str()]);
    let on_first = first.events().len();
    wallet.notify("pwc.event", fx::event("op-1", "completed")).await;
    assert_eq!(events.next().await.unwrap().operation_id.as_deref(), Some("op-1"));
    served(&mut wallet, "remote.ping", json!({}), client.ping())
        .await
        .unwrap();
    assert_eq!(first.events().len(), on_first);
}

#[tokio::test]
async fn unpair_deletes_the_pairing_and_closes() {
    let relay = Relay::start().await;
    let Paired {
        mut wallet,
        client,
        store,
    } = pair(&relay).await;
    let events = client.subscribe_events();
    served(&mut wallet, "remote.unpair", json!({"unpaired": true}), client.unpair())
        .await
        .unwrap();
    assert!(store.get().is_none());
    assert_eq!(client.ping().await, Err(Error::ConnectionClosed));
    assert_eq!(events.next().await.err(), Some(Error::ConnectionClosed));
    assert_eq!(
        client.subscribe_events().next().await.err(),
        Some(Error::ConnectionClosed)
    );
}

#[tokio::test]
async fn connect_remote_uses_the_stored_pairing() {
    let relay = Relay::start().await;
    let empty = Arc::new(MemoryStore::default());
    assert_eq!(
        Client::connect_remote(PROVIDER_ID, empty).await.err(),
        Some(Error::NotPaired)
    );

    let Paired {
        mut wallet,
        client,
        store,
    } = pair(&relay).await;
    let sent = relay.events().len();
    client.close().await;
    assert_eq!(client.ping().await, Err(Error::ConnectionClosed));
    assert!(store.get().is_some(), "closing keeps the pairing");

    let again = Client::connect_remote(PROVIDER_ID, store.clone()).await.unwrap();
    tokio::time::sleep(SHORT).await;
    assert_eq!(relay.events().len(), sent, "connecting sends nothing");
    assert_eq!(
        (again.client_id().as_str(), again.session_id().as_str()),
        ("cl-remote-1", "ss-remote-1")
    );
    assert_eq!(again.hello(), client.hello());
    served(&mut wallet, "remote.ping", json!({}), again.ping())
        .await
        .unwrap();
    let events = again.subscribe_events();
    wallet.notify("pwc.event", fx::event("op-1", "completed")).await;
    assert_eq!(events.next().await.unwrap().operation_id.as_deref(), Some("op-1"));

    // a stored pairing that is damaged
    let mut damaged = store.get().unwrap();
    damaged.transport_key = "zz".repeat(32);
    store.save(&damaged).unwrap();
    assert!(matches!(
        Client::connect_remote(PROVIDER_ID, store).await,
        Err(Error::Protocol(_))
    ));
}

#[tokio::test]
async fn wait_operation_polls_every_5_seconds_over_remote() {
    let relay = Relay::start().await;
    let Paired { mut wallet, client, .. } = pair(&relay).await;
    let waiting = tokio::spawn({
        let client = client.clone();
        async move { client.wait_operation("op-1", Duration::from_secs(60)).await }
    });
    let pending = fx::operation("psbt.sign", "awaiting_approval", None);
    wallet.serve("operation.get", pending.clone()).await;
    let first = Instant::now();
    let again = wallet
        .peer
        .recv_within(Duration::from_secs(8))
        .await
        .expect("a second poll");
    assert_eq!(again["method"], "operation.get");
    assert!(first.elapsed() >= Duration::from_millis(4_500), "{:?}", first.elapsed());
    wallet.answer(&again, pending).await;

    // the Operation's event makes it ask at once
    let second = Instant::now();
    wallet.notify("pwc.event", fx::event("op-1", "completed")).await;
    let done = fx::operation("psbt.sign", "completed", Some(fx::sign_result()));
    wallet.serve("operation.get", done).await;
    assert!(second.elapsed() < Duration::from_secs(2), "{:?}", second.elapsed());
    assert_eq!(waiting.await.unwrap().unwrap().state, OperationState::Completed);
}

#[tokio::test]
async fn a_relay_that_requires_nip42_authentication() {
    let relay = Relay::with_auth().await;
    let offer = RemoteOffer::open("Example Trader", vec![relay.url.clone()])
        .await
        .unwrap();
    let mut wallet = Wallet {
        peer: RemoteClient::authenticating(&[&relay]).await,
    };
    let s = wallet.scan(&offer.uri());
    wallet.send(&wallet.paired(&s.secret)).await;
    offer.wait().await.unwrap();
    let client = offer.confirm(Arc::new(MemoryStore::default())).await.unwrap();
    served(&mut wallet, "remote.ping", json!({}), client.ping())
        .await
        .unwrap();
    // every part of a large request passes
    let text = "x".repeat(15_000);
    let echoed = tokio::join!(client.request("x.echo", json!({"text": text})), async {
        let request = wallet.request().await;
        assert!(wallet.peer.last_parts > 1);
        wallet.answer(&request, json!({"ok": true})).await;
    });
    assert_eq!(echoed.0.unwrap(), json!({"ok": true}));
}

#[test]
fn file_store_keeps_pairings_private() {
    let dir = tempfile::tempdir().unwrap();
    let store = FileRemotePairingStore::new(dir.path().join("pairings"));
    assert_eq!(store.load("wallet-a").unwrap(), None);
    store.delete("wallet-a").unwrap();

    let first = RemotePairing {
        provider_id: "wallet-a".into(),
        client_id: "cl-1".into(),
        session_id: "ss-1".into(),
        transport_key: "11".repeat(32),
        provider_key: "22".repeat(32),
        relays: vec!["wss://relay.example.com".into()],
        provider_relays: vec!["wss://wallet.example.com".into()],
        provider: LocalProvider {
            name: "Wallet".into(),
            version: "1".into(),
        },
        pwc_version: "0.2.1".into(),
        max_message_bytes: 1_048_576,
    };
    store.save(&first).unwrap();
    let mode = |path: &str| std::fs::metadata(dir.path().join(path)).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode("pairings/wallet-a.remote.json"), 0o600);
    assert_eq!(mode("pairings"), 0o700);
    assert_eq!(store.load("wallet-a").unwrap(), Some(first.clone()));
    assert_eq!(store.load("wallet-b").unwrap(), None);

    let second = RemotePairing {
        client_id: "cl-2".into(),
        ..first
    };
    store.save(&second).unwrap();
    assert_eq!(store.load("wallet-a").unwrap(), Some(second));
    store.delete("wallet-a").unwrap();
    assert_eq!(store.load("wallet-a").unwrap(), None);
    assert!(store.load("../escape").is_err());

    // next to the credentials of LOCAL
    let credentials = FileCredentialStore::new(dir.path().join("pairings"));
    assert_eq!(credentials.load("wallet-a").unwrap(), None);
}

#[test]
fn handles_are_send_and_sync() {
    fn check<T: Send + Sync>() {}
    check::<RemoteOffer>();
    check::<Client>();
}
