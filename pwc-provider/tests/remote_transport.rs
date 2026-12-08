//! The REMOTE transport (PWC-TRANSPORT-REMOTE-001 v0.1.0) against the relay and the Client of the tests.

mod common;

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use common::probe::{Probe, Release};
use common::remote::{now, Relay, RemoteClient};
use common::{as_requested, rand_suffix, Harness};
use nostr::event::{Event, EventBuilder, FinalizeEvent, Kind, Tag};
use nostr::key::Keys;
use nostr::nips::nip44;
use pwc_provider::backend::BackendEvent;
use pwc_provider::prompt::Prompt;
use pwc_provider::provider::{Config, PairedClient, Provider};
use pwc_provider::remote::{self, Remote, RemoteError};
use pwc_provider::types::Id;
use serde_json::{json, Value};

const PROVIDER_ID: &str = "puritywallet";

struct Setup {
    h: Harness,
    relay: Relay,
    remote: Remote,
}

async fn setup() -> Setup {
    setup_on(Relay::start().await).await
}

async fn setup_on(relay: Relay) -> Setup {
    let h = Harness::start(Config::default()).await;
    let remote = remote::start(h.provider.clone(), PROVIDER_ID, std::slice::from_ref(&relay.url)).unwrap();
    Setup { h, relay, remote }
}

/// Pairs `c`, approving the prompt; checks the SAS of the prompt against the Client's.
async fn pair(h: &mut Harness, remote: &Remote, c: &mut RemoteClient) -> (PairedClient, Value) {
    let uri = c.uri();
    let answer = async {
        match h.next_prompt().await {
            Prompt::RemotePairing { request, reply } => {
                reply.send(true).unwrap();
                request
            }
            _ => panic!("expected a remote pairing prompt"),
        }
    };
    let (client, request) = tokio::join!(remote.pair(&uri), answer);
    let params = c.paired().await;
    assert_eq!(request.sas, c.sas());
    (client.unwrap(), params)
}

/// A Client paired through the relay of `s`.
async fn client(s: &mut Setup) -> RemoteClient {
    let mut c = RemoteClient::new(&[&s.relay]).await;
    pair(&mut s.h, &s.remote, &mut c).await;
    c
}

/// Requests `scopes` and approves them as requested.
async fn grant(h: &mut Harness, c: &mut RemoteClient, scopes: &[&str]) -> Value {
    let key = format!("k-{}", rand_suffix());
    let op = c
        .ok(
            "session.requestPermissions",
            json!({"scopes": scopes, "idempotency_key": key}),
        )
        .await;
    let backend = h.backend.clone();
    h.answer_permissions(|r| Some(as_requested(&backend, r))).await;
    let done = c.wait(op["operation_id"].as_str().unwrap()).await;
    assert_eq!(done["state"], "completed", "{done}");
    done
}

/// Publishes `event` and checks that the Provider neither answers it nor stops answering.
async fn dropped(c: &mut RemoteClient, event: Value) {
    c.publish(&event).await;
    c.no_message().await;
    c.ok("remote.ping", json!({})).await;
}

/// Sends `method` until the Provider answers, for a Provider that is connecting to its relays (§8); returns the
/// result.
async fn until_answered(c: &mut RemoteClient, method: &str) -> Value {
    let deadline = tokio::time::Instant::now() + common::remote::WAIT;
    let answer = loop {
        c.send_request(method, json!({})).await;
        if let Some(v) = c.recv_within(Duration::from_millis(300)).await {
            break v["result"].clone();
        }
        assert!(tokio::time::Instant::now() < deadline, "the Provider did not answer");
    };
    while c.recv_within(Duration::from_millis(300)).await.is_some() {}
    assert!(answer.is_object(), "{answer}");
    answer
}

fn ping(id: &str) -> String {
    json!({"jsonrpc": "2.0", "id": id, "method": "remote.ping", "params": {}}).to_string()
}

#[tokio::test]
async fn pairing_shows_the_sas_and_sends_remote_paired() {
    let mut s = setup().await;
    let mut c = RemoteClient::new(&[&s.relay]).await;
    let uri = c.uri();
    let answer = async {
        match s.h.next_prompt().await {
            Prompt::RemotePairing { request, reply } => {
                assert!(!reply.is_closed());
                reply.send(true).unwrap();
                request
            }
            _ => panic!("expected a remote pairing prompt"),
        }
    };
    let (paired, request) = tokio::join!(s.remote.pair(&uri), answer);
    let paired = paired.unwrap();
    let p = c.paired().await;

    assert_eq!(request.claimed_name.as_str(), "Remote test client");
    assert_eq!(request.relays, c.relays);
    assert_eq!(request.client_key, c.keys.public_key().to_hex());
    assert_eq!(request.sas, c.sas());
    assert!(request.sas.len() == 6 && request.sas.bytes().all(|b| b.is_ascii_digit()));
    let shown = Prompt::RemotePairing {
        request: request.clone(),
        reply: tokio::sync::oneshot::channel().0,
    }
    .to_string();
    assert!(shown.contains(&request.sas) && shown.contains("unverified") && shown.contains(&s.relay.url));

    assert_eq!(p["client_id"], json!(paired.client_id));
    assert_eq!(p["pwc_version"], "0.2.1");
    assert_eq!(p["provider_id"], PROVIDER_ID);
    assert_eq!(p["provider"]["name"], "PWC Provider");
    assert_eq!(p["relays"], json!([s.relay.url]));
    assert_eq!(p["max_message_bytes"], 1_048_576);
    assert!(p.get("wake_url").is_none());

    let remote = paired.remote.clone().expect("a REMOTE pairing");
    assert_eq!(remote.client_key, c.keys.public_key().to_hex());
    assert_eq!(remote.relays, c.relays);
    assert_eq!(paired.claimed_name.as_str(), "Remote test client");
    assert_eq!(s.h.provider.paired_clients(), vec![paired.clone()]);

    // REMOTE §7: the pairing is the session.
    let session = c.ok("session.getInfo", json!({})).await;
    assert_eq!(session["session_id"], p["session_id"]);
    assert_eq!(session["created_at"], json!(paired.paired_at));
    // §4.5: pairing grants no scope.
    assert_eq!(session["grant_ids"], json!([]));
    assert_eq!(
        c.fails("account.getBalance", json!({"account_id": "a-regtest-wpkh"}))
            .await,
        "PERMISSION_REQUIRED"
    );
}

#[tokio::test]
async fn a_refused_pairing_sends_remote_pairing_rejected() {
    let mut s = setup().await;
    let mut c = RemoteClient::new(&[&s.relay]).await;
    let uri = c.uri();
    let answer = async {
        match s.h.next_prompt().await {
            Prompt::RemotePairing { reply, .. } => reply.send(false).unwrap(),
            _ => panic!("expected a remote pairing prompt"),
        }
    };
    let (r, _) = tokio::join!(s.remote.pair(&uri), answer);
    assert!(matches!(r, Err(RemoteError::Refused)), "{r:?}");
    let v = c.recv().await;
    assert_eq!(v["method"], "remote.pairingRejected");
    assert_eq!(
        v["params"],
        json!({"secret": bitcoin::hex::DisplayHex::to_lower_hex_string(&c.secret[..])})
    );
    assert!(s.h.provider.paired_clients().is_empty());
    c.no_message().await;
}

#[tokio::test]
async fn a_pairing_prompt_that_is_not_answered_expires() {
    let config = Config {
        pairing_timeout: Duration::from_millis(100),
        ..Config::default()
    };
    let mut h = Harness::start(config).await;
    let relay = Relay::start().await;
    let remote = remote::start(h.provider.clone(), PROVIDER_ID, std::slice::from_ref(&relay.url)).unwrap();
    let c = RemoteClient::new(&[&relay]).await;
    let uri = c.uri();
    let (r, prompt) = tokio::join!(remote.pair(&uri), h.next_prompt());
    assert!(matches!(r, Err(RemoteError::Expired)), "{r:?}");
    match prompt {
        Prompt::RemotePairing { reply, .. } => assert!(reply.is_closed(), "the prompt is withdrawn"),
        _ => panic!("expected a remote pairing prompt"),
    }
    assert!(h.provider.paired_clients().is_empty());
}

#[tokio::test]
async fn invalid_pairing_uris_and_relays_are_refused_without_a_prompt() {
    let mut s = setup().await;
    let key = Keys::generate().public_key().to_hex();
    let good = format!("pwc-remote://{key}?v=1&secret=00112233445566778899aabbccddeeff&relay=wss%3A%2F%2Frelay.example.com&name=Example%20Trader");
    let nine: String = (0..9).map(|i| format!("&relay=wss%3A%2F%2Fr{i}.example.com")).collect();
    let bad = [
        "".to_string(),
        good.replacen("pwc-remote://", "nostrconnect://", 1),
        good.replacen(&key, &"1".repeat(63), 1),
        good.replacen(&key, &"A".repeat(64), 1),
        // not the x coordinate of a point on the curve
        good.replacen(&key, &"f".repeat(64), 1),
        good.replacen("v=1", "v=2", 1),
        good.replacen("v=1&", "", 1),
        good.replacen("ccddeeff", "ccddee", 1),
        good.replacen("ccddeeff", "CCDDEEFF", 1),
        good.replacen("&secret=00112233445566778899aabbccddeeff", "", 1),
        good.replacen("&relay=wss%3A%2F%2Frelay.example.com", "", 1),
        good.replacen("wss%3A", "ws%3A", 1),
        good.replacen("wss%3A", "https%3A", 1),
        good.replacen("&relay=wss%3A%2F%2Frelay.example.com", &nine, 1),
        good.replacen("&name=Example%20Trader", "", 1),
        good.replacen("Example%20Trader", "Example%0ATrader", 1),
        good.replacen("Example%20Trader", "%FF", 1),
    ];
    for uri in &bad {
        let r = s.remote.pair(uri).await;
        assert!(matches!(r, Err(RemoteError::InvalidUri(_))), "{uri}: {r:?}");
    }
    s.h.no_prompt().await;

    let start = |relays: &[&str]| {
        let relays: Vec<String> = relays.iter().map(|r| r.to_string()).collect();
        remote::start(s.h.provider.clone(), PROVIDER_ID, &relays).map(|_| ())
    };
    assert!(matches!(start(&[]), Err(RemoteError::InvalidRelay(_))));
    assert!(matches!(
        start(&["ws://relay.example.com"]),
        Err(RemoteError::InvalidRelay(_))
    ));
    assert!(matches!(
        start(&["https://relay.example.com"]),
        Err(RemoteError::InvalidRelay(_))
    ));
    assert!(start(&["wss://relay.example.com", "ws://127.0.0.1:1"]).is_ok());
}

#[tokio::test]
async fn pairing_fails_when_no_relay_of_the_client_takes_the_message() {
    let mut s = setup().await;
    let mut c = RemoteClient::new(&[&s.relay]).await;
    // A loopback port that nothing listens on.
    let closed = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        format!("ws://{}", l.local_addr().unwrap())
    };
    c.relays = vec![closed];
    let uri = c.uri();
    let answer = async {
        match s.h.next_prompt().await {
            Prompt::RemotePairing { reply, .. } => reply.send(true).unwrap(),
            _ => panic!("expected a remote pairing prompt"),
        }
    };
    let (r, _) = tokio::time::timeout(Duration::from_secs(20), async {
        tokio::join!(s.remote.pair(&uri), answer)
    })
    .await
    .unwrap();
    assert!(matches!(r, Err(RemoteError::RelayUnavailable)), "{r:?}");
    assert!(s.h.provider.paired_clients().is_empty());
}

/// A relay that queues its input drops what a connection sent just before it closed, so the Provider waits for
/// the relay's `OK` before it closes a connection.
#[tokio::test]
async fn the_last_message_reaches_a_relay_that_takes_time() {
    let mut h = Harness::start(Config::default()).await;
    let relay = Relay::slow().await;
    let remote = remote::start(h.provider.clone(), PROVIDER_ID, std::slice::from_ref(&relay.url)).unwrap();

    let mut refused = RemoteClient::new(&[&relay]).await;
    let mut c = RemoteClient::new(&[&relay]).await;
    // Until the relay has the subscriptions of the two Clients.
    tokio::time::sleep(Duration::from_secs(1)).await;
    let uri = refused.uri();
    let (outcome, _) = tokio::join!(remote.pair(&uri), async {
        match h.next_prompt().await {
            Prompt::RemotePairing { reply, .. } => reply.send(false).unwrap(),
            _ => panic!("expected a remote pairing prompt"),
        }
    });
    assert!(matches!(outcome, Err(RemoteError::Refused)));
    assert_eq!(refused.recv().await["method"], "remote.pairingRejected");

    pair(&mut h, &remote, &mut c).await;
    assert_eq!(c.ok("remote.unpair", json!({})).await, json!({"unpaired": true}));
}

/// The Client answers `remote.paired` on the Provider's relays at once, so the Provider subscribes there before
/// it sends the message.
#[tokio::test]
async fn the_provider_listens_on_its_relays_before_it_announces_them() {
    let mut h = Harness::start(Config::default()).await;
    let (own, of_client) = (Relay::slow().await, Relay::start().await);
    let remote = remote::start(h.provider.clone(), PROVIDER_ID, std::slice::from_ref(&own.url)).unwrap();
    let mut c = RemoteClient::new(&[&of_client]).await;
    pair(&mut h, &remote, &mut c).await;
    assert_eq!(c.ok("remote.ping", json!({})).await, json!({}));
}

/// A Client whose relay limits writes for `period`, paired: the relay accepted `remote.paired` and refuses
/// the event after it.
async fn limited(period: u64) -> (Harness, Relay, Relay, Remote, RemoteClient) {
    let mut h = Harness::start(Config::default()).await;
    let (own, of_client) = (
        Relay::start().await,
        Relay::rate_limiting(Duration::from_secs(period)).await,
    );
    let remote = remote::start(h.provider.clone(), PROVIDER_ID, std::slice::from_ref(&own.url)).unwrap();
    let mut c = RemoteClient::new(&[&of_client]).await;
    pair(&mut h, &remote, &mut c).await;
    (h, own, of_client, remote, c)
}

/// A connection sends an event after the relay answered the one before, so that of three answers at once
/// the relay refuses one. After that its connection sends nothing for 30 seconds; then the refused event
/// arrives, and those that waited.
#[tokio::test]
async fn a_connection_pauses_after_a_relay_refused_an_event_as_rate_limited() {
    let (_h, _own, of_client, _remote, mut c) = limited(20).await;
    let sent = tokio::time::Instant::now();
    let mut ids = std::collections::BTreeSet::new();
    for _ in 0..3 {
        ids.insert(c.send_request("remote.ping", json!({})).await);
    }
    for _ in 0..3 {
        let answer = c.recv_within(Duration::from_secs(40)).await.expect("an answer");
        assert!(ids.remove(&answer["id"].as_u64().unwrap()), "{answer}");
    }
    assert!(sent.elapsed() >= Duration::from_secs(30), "{:?}", sent.elapsed());
    assert_eq!(of_client.refusals(), 1, "nothing was sent during the pause");
    assert_eq!(of_client.events().len(), 4);
}

/// An event that one relay of the Client refused as rate-limited and another accepted is not sent again.
#[tokio::test]
async fn an_event_that_another_relay_accepted_is_not_sent_again() {
    let mut h = Harness::start(Config::default()).await;
    let (own, plain) = (Relay::start().await, Relay::recording().await);
    let limiting = Relay::rate_limiting(Duration::from_secs(20)).await;
    let remote = remote::start(h.provider.clone(), PROVIDER_ID, std::slice::from_ref(&own.url)).unwrap();
    let mut c = RemoteClient::new(&[&plain, &limiting]).await;
    pair(&mut h, &remote, &mut c).await;

    assert_eq!(c.ok("remote.ping", json!({})).await, json!({}));
    assert!(c.recv_within(Duration::from_secs(33)).await.is_none());
    assert_eq!(
        (plain.events().len(), limiting.events().len(), limiting.refusals()),
        (2, 1, 1)
    );
}

/// An event that the relay refuses again after the pause is sent once more, 60 seconds later.
#[tokio::test]
async fn an_event_refused_twice_as_rate_limited_waits_60_seconds_more() {
    let (_h, _own, of_client, _remote, mut c) = limited(45).await;
    let sent = tokio::time::Instant::now();
    let id = c.send_request("remote.ping", json!({})).await;
    let answer = c.recv_within(Duration::from_secs(100)).await.expect("an answer");
    assert_eq!(answer["id"], json!(id));
    assert!(sent.elapsed() >= Duration::from_secs(90), "{:?}", sent.elapsed());
    assert_eq!(of_client.refusals(), 2);
}

/// An event refused three times is given up, and the connection sends what comes next.
#[tokio::test]
async fn an_event_refused_three_times_as_rate_limited_is_given_up() {
    let (_h, _own, of_client, _remote, mut c) = limited(600).await;
    c.send_request("remote.ping", json!({})).await;
    assert!(c.recv_within(Duration::from_secs(95)).await.is_none());
    assert_eq!(of_client.refusals(), 3);

    c.send_request("remote.ping", json!({})).await;
    assert!(c.recv_within(Duration::from_secs(2)).await.is_none());
    assert_eq!(of_client.refusals(), 4, "the next event was sent at once");
}

/// The pairing exists once a relay of the Client accepted `remote.paired`, not once it was sent.
#[tokio::test]
async fn pairing_fails_when_the_relay_of_the_client_refuses_the_message() {
    let mut h = Harness::start(Config::default()).await;
    let (own, refusing) = (Relay::start().await, Relay::refusing().await);
    let remote = remote::start(h.provider.clone(), PROVIDER_ID, std::slice::from_ref(&own.url)).unwrap();
    let c = RemoteClient::new(&[&refusing]).await;
    let uri = c.uri();
    let (outcome, _) = tokio::join!(remote.pair(&uri), async {
        match h.next_prompt().await {
            Prompt::RemotePairing { reply, .. } => reply.send(true).unwrap(),
            _ => panic!("expected a remote pairing prompt"),
        }
    });
    assert!(matches!(outcome, Err(RemoteError::RelayUnavailable)), "{outcome:?}");
    assert!(h.provider.paired_clients().is_empty());
}

#[tokio::test]
async fn remote_methods_and_json_rpc_errors() {
    let mut s = setup().await;
    let mut c = client(&mut s).await;
    assert_eq!(c.ok("remote.ping", json!({})).await, json!({}));
    assert_eq!(c.fails("remote.ping", json!({"x": 1})).await, "INVALID_ARGUMENT");
    assert_eq!(c.fails("remote.nope", json!({})).await, "UNSUPPORTED_METHOD");
    assert_eq!(
        c.fails("local.hello", json!({"protocols": ["pwc-local/1"]})).await,
        "UNSUPPORTED_METHOD"
    );
    let v = c.call("pwc.getCapabilities", json!({})).await;
    assert_eq!(v["result"]["pwc_version"], "0.2.1");
    // LOCAL §4.3, by reference from REMOTE §5.3
    let v = c.call("x.y", json!({})).await;
    assert_eq!(
        (&v["error"]["code"], &v["error"]["data"]["message"]),
        (&json!(1000), &v["error"]["message"])
    );
    c.send_plain("{not json").await;
    let v = c.recv().await;
    assert_eq!((&v["id"], &v["error"]["code"]), (&Value::Null, &json!(-32700)));
    c.send_plain(r#"{"jsonrpc":"2.0","id":5,"method":"remote.ping"}"#).await;
    let v = c.recv().await;
    assert_eq!((&v["id"], &v["error"]["code"]), (&json!(5), &json!(-32600)));
    c.send_plain("[]").await;
    let v = c.recv().await;
    assert_eq!((&v["id"], &v["error"]["code"]), (&Value::Null, &json!(-32600)));
    // a notification gets no answer
    c.send_plain(r#"{"jsonrpc":"2.0","method":"remote.ping","params":{}}"#)
        .await;
    c.no_message().await;
}

#[tokio::test]
async fn update_relays_moves_the_providers_messages_to_the_new_relays() {
    let mut s = setup_on(Relay::recording().await).await;
    let mut c = client(&mut s).await;
    for relays in [
        json!([]),
        json!(["https://relay.example.com"]),
        json!(["ws://relay.example.com"]),
        json!((0..9).map(|i| format!("wss://r{i}.example.com")).collect::<Vec<_>>()),
    ] {
        assert_eq!(
            c.fails("remote.updateRelays", json!({ "relays": relays })).await,
            "INVALID_ARGUMENT"
        );
    }
    assert_eq!(c.fails("remote.updateRelays", json!({})).await, "INVALID_ARGUMENT");

    let second = Relay::recording().await;
    c.listen(&second.url).await;
    let before = second.events().len();
    assert_eq!(
        c.ok("remote.updateRelays", json!({"relays": [second.url]})).await,
        json!({})
    );
    assert_eq!(second.events().len(), before + 1, "the answer goes to the new relay");
    let provider_key = c.provider_key.unwrap().to_hex();
    let from_provider = |r: &Relay| r.events().iter().filter(|e| e["pubkey"] == json!(provider_key)).count();
    let on_first = from_provider(&s.relay);
    c.ok("remote.ping", json!({})).await;
    assert_eq!(from_provider(&s.relay), on_first, "nothing more on the old relay");
    assert_eq!(from_provider(&second), 2);
    let listed = s.h.provider.paired_clients();
    assert_eq!(listed[0].remote.as_ref().unwrap().relays, vec![second.url.clone()]);
}

#[tokio::test]
async fn r05_r06_events_that_fail_authentication_are_dropped() {
    let mut s = setup().await;
    let mut c = client(&mut s).await;
    let provider = c.provider_key.unwrap();
    let json_of = |e: &Event| serde_json::to_value(e).unwrap();

    // R-05: signed by a key other than the pinned one
    let other = Keys::generate();
    let e = RemoteClient::event_from(&other, &provider, &ping("other"), now());
    dropped(&mut c, json_of(&e)).await;

    // R-06: an invalid signature, and an id that is not the hash of the event
    let good = json_of(&c.event(&ping("sig")));
    let mut bad = good.clone();
    let sig = bad["sig"].as_str().unwrap().to_string();
    let flipped = if sig.starts_with('0') { "1" } else { "0" };
    bad["sig"] = json!(format!("{flipped}{}", &sig[1..]));
    dropped(&mut c, bad).await;
    let mut bad = json_of(&c.event(&ping("id")));
    bad["id"] = good["id"].clone();
    dropped(&mut c, bad).await;

    // §5.4: the `p` tag must be the Provider's key, and the only tag (§5.1)
    let e = RemoteClient::event_from(&c.keys, &other.public_key(), &ping("p"), now());
    dropped(&mut c, json_of(&e)).await;
    let content = nip44::encrypt(c.keys.secret_key(), &provider, ping("tags"), nip44::Version::V2).unwrap();
    let build = |kind: u16, tags: Vec<Tag>| {
        json_of(
            &EventBuilder::new(Kind::Custom(kind), content.clone())
                .tags(tags)
                .finalize(&c.keys)
                .unwrap(),
        )
    };
    let p = Tag::public_key(provider);
    let two = build(27180, vec![p.clone(), Tag::public_key(other.public_key())]);
    let none = build(27180, vec![]);
    let kind = build(27181, vec![p.clone()]);
    for e in [two, none, kind] {
        dropped(&mut c, e).await;
    }

    // §5.3: content that does not decrypt
    let e = EventBuilder::new(Kind::Custom(27180), "AgAAAA==")
        .tag(p)
        .finalize(&c.keys)
        .unwrap();
    dropped(&mut c, json_of(&e)).await;
}

#[tokio::test]
async fn r07_events_outside_the_time_window_are_dropped() {
    let mut s = setup().await;
    let mut c = client(&mut s).await;
    let provider = c.provider_key.unwrap();
    for created_at in [now() - 301, now() + 305] {
        let e = RemoteClient::event_from(&c.keys, &provider, &ping("late"), created_at);
        dropped(&mut c, serde_json::to_value(&e).unwrap()).await;
    }
    let e = RemoteClient::event_from(&c.keys, &provider, &ping("in-time"), now() - 290);
    c.publish(&serde_json::to_value(&e).unwrap()).await;
    assert_eq!(c.recv().await["id"], "in-time");
}

#[tokio::test]
async fn r08_an_event_delivered_twice_is_processed_once() {
    let mut h = Harness::start(Config::default()).await;
    let (a, b) = (Relay::recording().await, Relay::recording().await);
    let remote = remote::start(h.provider.clone(), PROVIDER_ID, &[a.url.clone(), b.url.clone()]).unwrap();
    let mut c = RemoteClient::new(&[&a]).await;
    let (_, p) = pair(&mut h, &remote, &mut c).await;
    assert_eq!(p["relays"], json!([a.url, b.url]));

    // through both relays of the Provider
    let e = serde_json::to_value(c.event(&ping("twice"))).unwrap();
    c.publish(&e).await;
    assert_eq!(c.recv().await["id"], "twice");
    c.no_message().await;
    assert_eq!(a.events().iter().filter(|x| x["id"] == e["id"]).count(), 1);
    assert_eq!(b.events().iter().filter(|x| x["id"] == e["id"]).count(), 1);
    // and a replay
    c.publish(&e).await;
    c.no_message().await;
}

#[tokio::test]
async fn r09_large_messages_are_split_and_reassembled_in_any_order() {
    let mut s = setup().await;
    let mut c = client(&mut s).await;

    // To the Provider: 20,000 bytes in 4 parts, the last part first. The id is at the end of the message.
    let fixed = r#"{"jsonrpc":"2.0","method":"remote.ping","params":{"pad":""},"id":"tail"}"#.len();
    let request = format!(
        r#"{{"jsonrpc":"2.0","method":"remote.ping","params":{{"pad":"{}"}},"id":"tail"}}"#,
        "a".repeat(20_000 - fixed)
    );
    assert_eq!(request.len(), 20_000);
    let mut parts = c.split(&request);
    assert_eq!(parts.len(), 4);
    parts.reverse();
    for p in parts {
        let e = c.event(&p);
        c.publish(&serde_json::to_value(&e).unwrap()).await;
    }
    let v = c.recv().await;
    assert_eq!(
        (&v["id"], &v["error"]["data"]["code"]),
        (&json!("tail"), &json!("INVALID_ARGUMENT"))
    );

    // From the Provider: the answer names the method, so it is larger than 8,192 bytes.
    let method = format!("x.{}", "y".repeat(9_000));
    let v = c.call(&method, json!({})).await;
    assert_eq!(v["error"]["data"]["code"], "UNSUPPORTED_METHOD");
    assert!(v["error"]["message"].as_str().unwrap().contains(&method));
    let len = v.to_string().len();
    assert!(len > 8192);
    assert_eq!(c.last_parts, len.div_ceil(6000));
}

#[tokio::test]
async fn r11_a_message_above_the_limit_is_dropped() {
    let mut s = setup().await;
    let mut c = client(&mut s).await;
    let fixed = r#"{"jsonrpc":"2.0","id":"big","method":"remote.ping","params":{"pad":""}}"#.len();
    let message = |len: usize| {
        format!(
            r#"{{"jsonrpc":"2.0","id":"big","method":"remote.ping","params":{{"pad":"{}"}}}}"#,
            "a".repeat(len - fixed)
        )
    };
    c.send_plain(&message(1_048_577)).await;
    c.no_message().await;
    c.send_plain(&message(1_048_576)).await;
    let v = c.recv().await;
    assert_eq!(
        (&v["id"], &v["error"]["data"]["code"]),
        (&json!("big"), &json!("INVALID_ARGUMENT"))
    );
}

#[tokio::test]
async fn r12_a_request_lost_while_offline_and_retried_gives_one_operation() {
    let mut s = setup().await;
    let mut c = client(&mut s).await;
    let request = json!({"scopes": ["wallets:read"], "idempotency_key": "retry-1"});

    drop(s.remote);
    tokio::time::sleep(Duration::from_millis(100)).await;
    c.send_request("session.requestPermissions", request.clone()).await;
    c.no_message().await;

    let remote = remote::start(s.h.provider.clone(), PROVIDER_ID, std::slice::from_ref(&s.relay.url)).unwrap();
    until_answered(&mut c, "remote.ping").await;
    let first = c.ok("session.requestPermissions", request.clone()).await;
    let second = c.ok("session.requestPermissions", request).await;
    assert_eq!(first["operation_id"], second["operation_id"]);
    assert!(matches!(s.h.next_prompt().await, Prompt::Permissions { .. }));
    s.h.no_prompt().await;
    drop(remote);
}

#[tokio::test]
async fn r14_remote_unpair_revokes_the_grants_and_ends_the_pairing() {
    let mut s = setup().await;
    let mut c = client(&mut s).await;
    let done = grant(&mut s.h, &mut c, &["wallets:read"]).await;
    let grant_id = done["result"]["grants"][0]["grant_id"].clone();
    assert_eq!(c.fails("remote.unpair", json!({"x": 1})).await, "INVALID_ARGUMENT");
    assert_eq!(c.ok("remote.unpair", json!({})).await, json!({"unpaired": true}));
    assert!(s.h.provider.paired_clients().is_empty());
    let grants = s.h.provider.grants();
    let g = grants.iter().find(|g| g["grant_id"] == grant_id).unwrap();
    assert_eq!(g["status"], "revoked");
    // the transport key is gone from the state
    let state = String::from_utf8(s.h.provider.save_state()).unwrap();
    assert!(!state.contains("transport_key"), "{state}");
    // later events from the Client are dropped
    c.send_request("remote.ping", json!({})).await;
    c.no_message().await;
}

#[tokio::test]
async fn the_user_removes_a_pairing_in_the_wallet() {
    let mut s = setup().await;
    let mut c = client(&mut s).await;
    let mut other = client(&mut s).await;
    let id = s.h.provider.paired_clients()[0].client_id.clone();
    let (gone, kept) = if c.ok("session.getInfo", json!({})).await["client_id"] == json!(id) {
        (&mut c, &mut other)
    } else {
        (&mut other, &mut c)
    };
    s.h.provider.unpair_client(id.as_str());
    assert_eq!(s.h.provider.paired_clients().len(), 1);
    gone.send_request("remote.ping", json!({})).await;
    gone.no_message().await;
    kept.ok("remote.ping", json!({})).await;
}

#[tokio::test]
async fn r15_every_pairing_has_new_keys() {
    let mut s = setup().await;
    let a = client(&mut s).await;
    let b = client(&mut s).await;
    let keys = [
        a.provider_key.unwrap(),
        b.provider_key.unwrap(),
        a.keys.public_key(),
        b.keys.public_key(),
    ];
    let distinct: std::collections::HashSet<_> = keys.iter().collect();
    assert_eq!(distinct.len(), 4);
    // The Provider subscribes with one key per connection (§5.2).
    let state: Value = serde_json::from_slice(&s.h.provider.save_state()).unwrap();
    let secrets: std::collections::HashSet<String> = state["clients"]
        .as_object()
        .unwrap()
        .values()
        .map(|c| c["remote"]["transport_key"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(secrets.len(), 2);
}

#[tokio::test]
async fn r18_events_only_with_the_scope() {
    let mut s = setup().await;
    let mut listener = client(&mut s).await;
    let mut no_events = client(&mut s).await;
    grant(&mut s.h, &mut listener, &["events:read", "balances:read"]).await;
    grant(&mut s.h, &mut no_events, &["balances:read"]).await;
    assert_eq!(listener.next_event().await["event_type"], "operation.stateChanged");
    s.h.provider.notify(BackendEvent::BalanceChanged {
        account_id: Id("a-regtest-wpkh".into()),
    });
    let e = listener.next_event().await;
    assert_eq!(
        (&e["event_type"], &e["account_id"]),
        (&json!("account.balanceChanged"), &json!("a-regtest-wpkh"))
    );
    no_events.no_message().await;
    assert!(no_events.events.is_empty());
}

#[tokio::test]
async fn prompts_of_a_remote_client_show_its_transport_key() {
    let mut s = setup().await;
    let mut c = client(&mut s).await;
    c.ok(
        "session.requestPermissions",
        json!({"scopes": ["wallets:read"], "idempotency_key": "k"}),
    )
    .await;
    let key = c.keys.public_key().to_hex();
    let request = s.h.answer_permissions(|_| None).await;
    let remote = request.requester.remote.clone().expect("a REMOTE requester");
    assert_eq!(remote.client_key, key);
    assert!(request.requester.to_string().contains(&key));
}

#[tokio::test]
async fn a_relay_that_requires_nip42_authentication() {
    let mut h = Harness::start(Config::default()).await;
    let relay = Relay::with_auth().await;
    let remote = remote::start(h.provider.clone(), PROVIDER_ID, std::slice::from_ref(&relay.url)).unwrap();
    let mut c = RemoteClient::authenticating(&[&relay]).await;
    pair(&mut h, &remote, &mut c).await;
    c.ok("remote.ping", json!({})).await;
    // every part of a large answer passes
    let v = c.call(&format!("x.{}", "y".repeat(9_000)), json!({})).await;
    assert_eq!(v["error"]["data"]["code"], "UNSUPPORTED_METHOD");
    assert!(c.last_parts > 1);
}

#[tokio::test]
async fn a_lost_relay_connection_is_made_again() {
    let mut s = setup_on(Relay::recording().await).await;
    let mut c = client(&mut s).await;
    s.relay.drop_connections();
    tokio::time::sleep(Duration::from_millis(100)).await;
    c.reconnect().await;
    until_answered(&mut c, "remote.ping").await;
}

#[tokio::test]
async fn pairings_survive_in_the_snapshot() {
    let mut s = setup().await;
    let mut c = client(&mut s).await;
    let session = c.ok("session.getInfo", json!({})).await;
    grant(&mut s.h, &mut c, &["wallets:read"]).await;
    let listed = s.h.provider.paired_clients();
    let snapshot = s.h.provider.save_state();
    let Setup { h, relay, remote } = s;
    drop(remote);
    drop(h);

    let backend = Arc::new(pwc_provider::memory::MemoryBackend::demo());
    let (provider, _prompts) = Provider::with_state(backend, Config::default(), &snapshot).unwrap();
    assert_eq!(provider.paired_clients(), listed);
    // Other relays for new pairings: the old pairing keeps the relay it announced.
    let _remote = remote::start(provider.clone(), PROVIDER_ID, &["wss://relay.example.com".to_string()]).unwrap();
    let again = until_answered(&mut c, "session.getInfo").await;
    assert_eq!(again["session_id"], session["session_id"]);
    assert_eq!(again["created_at"], session["created_at"]);
    assert_eq!(again["grant_ids"].as_array().unwrap().len(), 1);
    drop(relay);
}

#[tokio::test]
async fn local_and_remote_serve_one_provider() {
    let mut s = setup().await;
    let mut remote_client = client(&mut s).await;
    let (mut local_client, local_id, _) = s.h.pair().await;
    local_client.ok("session.getInfo", json!({})).await;
    remote_client.ok("remote.ping", json!({})).await;
    let listed = s.h.provider.paired_clients();
    assert_eq!(listed.len(), 2);
    let (local, remote): (Vec<_>, Vec<_>) = listed.iter().partition(|c| c.remote.is_none());
    assert_eq!(local[0].client_id.as_str(), local_id);
    // A REMOTE pairing has no LOCAL credential.
    let mut conn = s.h.connect().await;
    let hello = conn.hello().await;
    let v = conn
        .authenticate(&hello, remote[0].client_id.as_str(), &[0u8; 32])
        .await;
    assert_eq!(common::code(&v), "UNAUTHENTICATED");
    // remote.* is not a LOCAL method
    assert_eq!(local_client.fails("remote.ping", json!({})).await, "UNSUPPORTED_METHOD");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn requests_of_a_pairing_run_concurrently_and_ids_are_not_reused() {
    let probe = Probe::new();
    let (provider, prompts) = Provider::new(probe.clone(), Config::default());
    let mut h = Harness::restart(probe.memory.clone(), provider, prompts).await;
    let relay = Relay::start().await;
    let remote = remote::start(h.provider.clone(), PROVIDER_ID, std::slice::from_ref(&relay.url)).unwrap();
    let mut c = RemoteClient::new(&[&relay]).await;
    pair(&mut h, &remote, &mut c).await;
    grant(&mut h, &mut c, &["balances:read"]).await;

    let _release = Release(probe.clone());
    probe.set_hold(true);
    let balance = json!({"account_id": "a-regtest-wpkh"});
    let held = c.send_request("account.getBalance", balance.clone()).await;
    while !probe.entered.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    // §5.5: a second request with an outstanding id
    c.send_plain(&json!({"jsonrpc": "2.0", "id": held, "method": "remote.ping", "params": {}}).to_string())
        .await;
    let v = c.recv().await;
    assert_eq!((&v["id"], &v["error"]["code"]), (&json!(held), &json!(-32600)));
    // other requests are answered while the first waits
    c.ok("remote.ping", json!({})).await;
    // 16 requests at a time; one more is refused
    let mut waiting = vec![held];
    for _ in 0..15 {
        waiting.push(c.send_request("account.getBalance", balance.clone()).await);
    }
    assert_eq!(c.fails("account.getBalance", balance).await, "RATE_LIMITED");
    c.ok("remote.ping", json!({})).await;
    probe.set_hold(false);
    let mut answered = Vec::new();
    for _ in 0..16 {
        let v = c.recv().await;
        assert!(v["result"].is_object(), "{v}");
        answered.push(v["id"].as_u64().unwrap());
    }
    answered.sort();
    assert_eq!(answered, waiting);
}
