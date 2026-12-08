//! The loopback relay of PWC-TRANSPORT-REMOTE-001 v0.2.0 §5.7: tests R-34 to R-38, the delivery of events, the
//! end of the relay, and a pairing and requests end to end between `pwc-client` and `pwc-provider`.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_util::{SinkExt, StreamExt};
use pwc_client::RemotePairing;
use pwc_loopback_relay::{LoopbackConfig, LoopbackRelay};
use pwc_provider::memory::MemoryBackend;
use pwc_provider::prompt::Prompt;
use pwc_provider::provider::{Config, Provider};
use serde_json::{json, Value};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

const WAIT: Duration = Duration::from_secs(5);
/// How long a test waits to see that nothing arrives.
const QUIET: Duration = Duration::from_millis(300);
const KIND: u64 = 27180;

async fn relay() -> LoopbackRelay {
    let config = LoopbackConfig {
        port: 0,
        ..LoopbackConfig::default()
    };
    LoopbackRelay::start(config).await.unwrap()
}

fn port(relay: &LoopbackRelay) -> u16 {
    let port = relay.url().strip_prefix("ws://127.0.0.1:").expect("a 127.0.0.1 URL");
    port.parse().unwrap()
}

async fn handshake(url: &str, origin: Option<&str>) -> Result<Ws, WsError> {
    let mut request = url.into_client_request().unwrap();
    if let Some(origin) = origin {
        request.headers_mut().insert("Origin", origin.parse().unwrap());
    }
    tokio_tungstenite::connect_async(request).await.map(|(ws, _)| ws)
}

async fn connect(relay: &LoopbackRelay) -> Ws {
    handshake(relay.url(), None).await.unwrap()
}

/// The HTTP status of a handshake: 101 when it succeeded.
fn status(handshake: Result<Ws, WsError>) -> u16 {
    match handshake {
        Ok(_) => 101,
        Err(WsError::Http(response)) => response.status().as_u16(),
        Err(e) => panic!("{e}"),
    }
}

async fn send(ws: &mut Ws, message: Value) {
    ws.send(Message::Text(message.to_string().into())).await.unwrap();
}

async fn recv_within(ws: &mut Ws, wait: Duration) -> Option<Value> {
    loop {
        match tokio::time::timeout(wait, ws.next()).await {
            Ok(Some(Ok(Message::Text(t)))) => return Some(serde_json::from_str(t.as_str()).unwrap()),
            Ok(Some(Ok(Message::Ping(_) | Message::Pong(_)))) => continue,
            _ => return None,
        }
    }
}

async fn recv(ws: &mut Ws) -> Value {
    recv_within(ws, WAIT).await.expect("a message from the relay")
}

async fn quiet(ws: &mut Ws) {
    if let Some(m) = recv_within(ws, QUIET).await {
        panic!("unexpected {m}");
    }
}

/// Whether the relay closes the connection within `WAIT`.
async fn closed(ws: &mut Ws) -> bool {
    let end = async {
        loop {
            match ws.next().await {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return,
                Some(Ok(_)) => {}
            }
        }
    };
    tokio::time::timeout(WAIT, end).await.is_ok()
}

fn key(n: u64) -> String {
    format!("{n:064x}")
}

/// An event of the NIP-01 shape to `p`. The relay checks neither its id nor its signature.
fn event(kind: u64, p: &str) -> Value {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let created_at = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    json!({
        "id": key(NEXT.fetch_add(1, Ordering::Relaxed)),
        "pubkey": key(0xa),
        "created_at": created_at,
        "kind": kind,
        "tags": [["p", p]],
        "content": "ciphertext",
        "sig": "0".repeat(128),
    })
}

fn filter(p: &[&str]) -> Value {
    json!({"kinds": [KIND], "#p": p})
}

async fn subscribe(ws: &mut Ws, id: &str, filter: Value) -> Value {
    send(ws, json!(["REQ", id, filter])).await;
    recv(ws).await
}

async fn publish(ws: &mut Ws, event: &Value) -> Value {
    send(ws, json!(["EVENT", event])).await;
    recv(ws).await
}

fn ok(event: &Value) -> Value {
    json!(["OK", event["id"], true, ""])
}

/// An address of this computer other than a loopback one, if it has one.
fn other_address() -> Option<std::net::IpAddr> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

#[test]
fn the_defaults() {
    assert_eq!(
        LoopbackConfig::default(),
        LoopbackConfig {
            port: 27180,
            max_connections: 128,
            max_subscriptions: 8,
            max_message_bytes: 262_144,
        }
    );
}

#[tokio::test]
async fn r34_the_relay_listens_on_127_0_0_1_only() {
    let relay = relay().await;
    let port = port(&relay);
    assert!(TcpStream::connect(("127.0.0.1", port)).await.is_ok());
    assert!(TcpStream::connect(("::1", port)).await.is_err());
    if let Some(ip) = other_address() {
        assert!(TcpStream::connect((ip, port)).await.is_err(), "reached through {ip}");
    }
}

#[tokio::test]
async fn r35_an_event_of_another_kind_is_refused_and_not_delivered() {
    let relay = relay().await;
    let p = key(1);
    let mut sub = connect(&relay).await;
    let reply = subscribe(&mut sub, "s", json!({"kinds": [1, KIND], "#p": [p]})).await;
    assert_eq!(reply, json!(["EOSE", "s"]));
    let mut publisher = connect(&relay).await;
    let other = event(1, &p);
    let reply = publish(&mut publisher, &other).await;
    assert_eq!(
        reply.as_array().unwrap()[..3],
        [json!("OK"), other["id"].clone(), json!(false)],
        "{reply}"
    );
    assert!(reply[3].as_str().unwrap().starts_with("invalid:"), "{reply}");
    quiet(&mut sub).await;

    let e = event(KIND, &p);
    assert_eq!(publish(&mut publisher, &e).await, ok(&e));
    assert_eq!(recv(&mut sub).await, json!(["EVENT", "s", e]));
}

#[tokio::test]
async fn events_not_of_the_nip01_shape_are_refused() {
    let relay = relay().await;
    let p = key(1);
    let mut sub = connect(&relay).await;
    subscribe(&mut sub, "s", filter(&[&p])).await;
    let mut publisher = connect(&relay).await;
    let good = event(KIND, &p);
    let mut bad = Vec::new();
    for member in ["pubkey", "created_at", "tags", "content", "sig"] {
        let mut e = good.clone();
        e.as_object_mut().unwrap().remove(member);
        bad.push(e);
    }
    let mut e = good.clone();
    e["pubkey"] = json!("not hex");
    bad.push(e);
    let mut e = good.clone();
    e["tags"] = json!([["p", 1]]);
    bad.push(e);
    for e in bad {
        let reply = publish(&mut publisher, &e).await;
        assert_eq!(
            reply.as_array().unwrap()[..3],
            [json!("OK"), good["id"].clone(), json!(false)],
            "{e}: {reply}"
        );
        assert!(reply[3].as_str().unwrap().starts_with("invalid:"), "{reply}");
    }
    quiet(&mut sub).await;

    // Without an id there is nothing to answer `OK` to.
    let mut e = good.clone();
    e.as_object_mut().unwrap().remove("id");
    let reply = publish(&mut publisher, &e).await;
    assert_eq!(reply[0], "NOTICE", "{reply}");
    for message in [
        json!("not an array"),
        json!(["AUTH", "x"]),
        json!(["COUNT", "c", filter(&[&p])]),
    ] {
        send(&mut publisher, message).await;
        assert_eq!(recv(&mut publisher).await[0], "NOTICE");
    }
    quiet(&mut sub).await;
}

#[tokio::test]
async fn r36_a_subscription_does_not_get_earlier_events() {
    let relay = relay().await;
    let p = key(1);
    let mut publisher = connect(&relay).await;
    let e = event(KIND, &p);
    assert_eq!(publish(&mut publisher, &e).await, ok(&e));
    let mut sub = connect(&relay).await;
    assert_eq!(subscribe(&mut sub, "s", filter(&[&p])).await, json!(["EOSE", "s"]));
    quiet(&mut sub).await;
}

#[tokio::test]
async fn r37_handshakes_from_web_pages_are_refused() {
    let relay = relay().await;
    for origin in [
        "https://site.example",
        "http://localhost",
        "null",
        "HTTPS://SITE.EXAMPLE",
    ] {
        assert_eq!(status(handshake(relay.url(), Some(origin)).await), 403, "{origin}");
    }
    for origin in [None, Some("chrome-extension://abcdefghijklmnopabcdefghijklmnop")] {
        let mut ws = handshake(relay.url(), origin).await.unwrap();
        let reply = subscribe(&mut ws, "s", filter(&[&key(1)])).await;
        assert_eq!(reply, json!(["EOSE", "s"]), "{origin:?}");
    }
}

#[tokio::test]
async fn r38_subscriptions_without_kind_27180_or_a_p_key_are_closed() {
    let relay = relay().await;
    let p = key(1);
    let mut ws = connect(&relay).await;
    for (id, filters) in [
        ("a", vec![json!({"kinds": [KIND]})]),
        ("b", vec![json!({"#p": [p]})]),
        ("c", vec![json!({"kinds": [1], "#p": [p]})]),
        ("d", vec![json!({"kinds": [KIND], "#p": []})]),
        ("e", vec![filter(&[&p]), json!({"kinds": [KIND]})]),
        ("f", vec![]),
    ] {
        let mut req = vec![json!("REQ"), json!(id)];
        req.extend(filters);
        send(&mut ws, Value::Array(req)).await;
        let reply = recv(&mut ws).await;
        assert_eq!(reply.as_array().unwrap()[..2], [json!("CLOSED"), json!(id)], "{reply}");
        assert!(reply[2].as_str().unwrap().starts_with("unsupported:"), "{reply}");
    }
    let mut publisher = connect(&relay).await;
    let e = event(KIND, &p);
    assert_eq!(publish(&mut publisher, &e).await, ok(&e));
    quiet(&mut ws).await;
}

#[tokio::test]
async fn r38_the_ninth_subscription_of_a_connection_is_closed() {
    let relay = relay().await;
    let mut ws = connect(&relay).await;
    for i in 0..8 {
        let id = format!("s{i}");
        assert_eq!(subscribe(&mut ws, &id, filter(&[&key(i)])).await, json!(["EOSE", id]));
    }
    let reply = subscribe(&mut ws, "s8", filter(&[&key(8)])).await;
    assert_eq!(
        reply.as_array().unwrap()[..2],
        [json!("CLOSED"), json!("s8")],
        "{reply}"
    );
    assert!(reply[2].as_str().unwrap().starts_with("error:"), "{reply}");
    // Replacing a subscription does not count; closing one makes room.
    assert_eq!(
        subscribe(&mut ws, "s0", filter(&[&key(0)])).await,
        json!(["EOSE", "s0"])
    );
    send(&mut ws, json!(["CLOSE", "s1"])).await;
    assert_eq!(
        subscribe(&mut ws, "s8", filter(&[&key(8)])).await,
        json!(["EOSE", "s8"])
    );

    let mut publisher = connect(&relay).await;
    let e = event(KIND, &key(1));
    assert_eq!(publish(&mut publisher, &e).await, ok(&e));
    quiet(&mut ws).await;
}

#[tokio::test]
async fn r38_the_129th_connection_is_refused() {
    let relay = relay().await;
    let mut open = Vec::new();
    for _ in 0..128 {
        open.push(connect(&relay).await);
    }
    assert_eq!(status(handshake(relay.url(), None).await), 503);
    drop(open.pop());
    let deadline = tokio::time::Instant::now() + WAIT;
    while status(handshake(relay.url(), None).await) != 101 {
        assert!(tokio::time::Instant::now() < deadline, "a closed connection makes room");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn r38_a_message_above_the_limit_closes_its_connection() {
    let relay = relay().await;
    let p = key(1);
    let mut sub = connect(&relay).await;
    subscribe(&mut sub, "s", filter(&[&p])).await;
    let mut ws = connect(&relay).await;
    let mut e = event(KIND, &p);
    e["content"] = json!("x".repeat(200_000));
    assert_eq!(publish(&mut ws, &e).await, ok(&e));
    assert_eq!(recv(&mut sub).await, json!(["EVENT", "s", e]));

    let mut e = event(KIND, &p);
    e["content"] = json!("x".repeat(262_144));
    send(&mut ws, json!(["EVENT", e])).await;
    assert!(closed(&mut ws).await);
    quiet(&mut sub).await;
}

#[tokio::test]
async fn an_event_reaches_every_matching_subscription_and_no_other() {
    let relay = relay().await;
    let (k1, k2, k3) = (key(1), key(2), key(3));
    let mut a = connect(&relay).await;
    subscribe(&mut a, "x", filter(&[&k1])).await;
    subscribe(&mut a, "y", filter(&[&k2])).await;
    let mut b = connect(&relay).await;
    subscribe(&mut b, "x", filter(&[&k3, &k1])).await;
    let mut c = connect(&relay).await;
    subscribe(&mut c, "z", filter(&[&k2])).await;
    subscribe(
        &mut c,
        "other-author",
        json!({"kinds": [KIND], "#p": [k1], "authors": [key(0xb)]}),
    )
    .await;
    subscribe(&mut c, "later", json!({"kinds": [KIND], "#p": [k1], "since": u32::MAX})).await;

    let mut publisher = connect(&relay).await;
    let e = event(KIND, &k1);
    assert_eq!(publish(&mut publisher, &e).await, ok(&e));
    assert_eq!(recv(&mut a).await, json!(["EVENT", "x", e]));
    assert_eq!(recv(&mut b).await, json!(["EVENT", "x", e]));
    quiet(&mut a).await;
    quiet(&mut b).await;
    quiet(&mut c).await;
    quiet(&mut publisher).await;

    // A closed subscription gets nothing more.
    send(&mut b, json!(["CLOSE", "x"])).await;
    let e = event(KIND, &k1);
    assert_eq!(publish(&mut publisher, &e).await, ok(&e));
    assert_eq!(recv(&mut a).await, json!(["EVENT", "x", e]));
    quiet(&mut b).await;
}

#[tokio::test]
async fn close_ends_every_connection() {
    let relay = relay().await;
    let url = relay.url().to_string();
    let (mut a, mut b) = (connect(&relay).await, connect(&relay).await);
    relay.close().await;
    assert!(closed(&mut a).await);
    assert!(closed(&mut b).await);
    assert!(handshake(&url, None).await.is_err());
}

#[tokio::test]
async fn dropping_the_relay_ends_every_connection() {
    let relay = relay().await;
    let url = relay.url().to_string();
    let mut a = connect(&relay).await;
    drop(relay);
    assert!(closed(&mut a).await);
    let deadline = tokio::time::Instant::now() + WAIT;
    while handshake(&url, None).await.is_ok() {
        assert!(tokio::time::Instant::now() < deadline, "the port is released");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn a_taken_port_fails_start() {
    let relay = relay().await;
    let config = LoopbackConfig {
        port: port(&relay),
        ..LoopbackConfig::default()
    };
    let e = LoopbackRelay::start(config).await.err().expect("the port is taken");
    assert_eq!(e.kind(), std::io::ErrorKind::AddrInUse);
}

#[tokio::test]
async fn pairing_and_requests_end_to_end() {
    let relay = relay().await;
    let relays = vec![relay.url().to_string()];
    let (provider, mut prompts) = Provider::new(Arc::new(MemoryBackend::demo()), Config::default());
    let sas = Arc::new(Mutex::new(None));
    tokio::spawn({
        let sas = sas.clone();
        async move {
            while let Some(prompt) = prompts.recv().await {
                if let Prompt::RemotePairing { request, reply } = prompt {
                    *sas.lock().unwrap() = Some(request.sas);
                    let _ = reply.send(true);
                }
            }
        }
    });
    let remote = pwc_provider::remote::start(provider, "pwc-loopback-test", &relays).unwrap();
    let pairing = RemotePairing::start("Loopback test", &relays).await.unwrap();
    let uri = pairing.uri().to_owned();
    let (paired, confirmation) = tokio::join!(remote.pair(&uri), pairing.wait());
    let (paired, confirmation) = (paired.unwrap(), confirmation.unwrap());
    let matches = Some(confirmation.sas()) == sas.lock().unwrap().as_deref();
    assert!(matches);
    let client = confirmation.confirm(matches).unwrap();
    assert_eq!(client.client_id(), paired.client_id.as_str());
    client.remote_ping().await.unwrap();
    client.get_capabilities().await.unwrap();
    client.get_session_info().await.unwrap();
}
