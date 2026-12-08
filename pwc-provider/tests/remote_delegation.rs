//! Delegated principals over REMOTE (PWC-TRANSPORT-REMOTE-001 v0.2.0 §4.6, §6.2) against the relay and the Client
//! of the tests.

mod common;

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use common::probe::{Probe, Release};
use common::remote::{Relay, RemoteClient};
use common::{as_requested, rand_suffix, Harness};
use pwc_provider::backend::BackendEvent;
use pwc_provider::memory::MemoryBackend;
use pwc_provider::prompt::{Delegation, PermissionRequest, Prompt, RemotePairingRequest};
use pwc_provider::provider::{Config, DelegatedPrincipal, PairedClient, Provider, RateLimit};
use pwc_provider::remote::{self, Remote, RemoteError};
use pwc_provider::types::Id;
use serde_json::{json, Value};

const PROVIDER_ID: &str = "puritywallet";
const ORIGIN: &str = "https://app.example";
const OTHER: &str = "https://other.example";

fn delegating() -> Config {
    Config {
        delegation: true,
        ..Config::default()
    }
}

struct Setup {
    h: Harness,
    relay: Relay,
    remote: Remote,
}

async fn setup(config: Config) -> Setup {
    let h = Harness::start(config).await;
    let relay = Relay::start().await;
    let remote = remote::start(h.provider.clone(), PROVIDER_ID, std::slice::from_ref(&relay.url)).unwrap();
    Setup { h, relay, remote }
}

/// Pairs `c`, approving the prompt; returns the pairing, the parameters of `remote.paired` and the prompt.
async fn pair(h: &mut Harness, remote: &Remote, c: &mut RemoteClient) -> (PairedClient, Value, RemotePairingRequest) {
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
    (client.unwrap(), params, request)
}

/// A Client paired as a delegator through the relay of `s`, and its pairing.
async fn delegator(s: &mut Setup) -> (RemoteClient, PairedClient) {
    let mut c = RemoteClient::new(&[&s.relay]).await;
    c.delegator = true;
    let (paired, _, _) = pair(&mut s.h, &s.remote, &mut c).await;
    (c, paired)
}

/// Opens a delegated session; returns its `delegate_id` and delegated `client_id`.
async fn open(c: &mut RemoteClient, origin: &str, private: bool) -> (Value, Value) {
    let r = c.open_delegate(origin, private).await;
    (r["delegate_id"].clone(), r["client_id"].clone())
}

/// Requests `scopes` for a delegated principal and approves them as requested; returns the prompt.
async fn grant(h: &mut Harness, c: &mut RemoteClient, delegate_id: &Value, scopes: &[&str]) -> PermissionRequest {
    let key = format!("k-{}", rand_suffix());
    let op = c
        .delegated_ok(
            delegate_id,
            "session.requestPermissions",
            json!({"scopes": scopes, "idempotency_key": key}),
        )
        .await;
    let backend = h.backend.clone();
    let request = h.answer_permissions(|r| Some(as_requested(&backend, r))).await;
    let done = c
        .delegated_wait(delegate_id, op["operation_id"].as_str().unwrap())
        .await;
    assert_eq!(done["state"], "completed", "{done}");
    request
}

/// Starts a permission request of a delegated principal and returns the code of its error, or `None` when it
/// waits for the User.
async fn ask(c: &mut RemoteClient, delegate_id: &Value) -> Option<String> {
    let params = json!({"scopes": ["wallets:read"], "idempotency_key": format!("k-{}", rand_suffix())});
    match c.delegated(delegate_id, "session.requestPermissions", params).await {
        Ok(op) => {
            assert_eq!(op["state"], "awaiting_approval", "{op}");
            None
        }
        Err(e) => Some(e["code"].as_str().unwrap().to_string()),
    }
}

fn balance() -> Value {
    json!({"account_id": "a-regtest-wpkh"})
}

fn grant_ids_of(provider: &Provider, client_id: &Value) -> Vec<Value> {
    provider
        .grants()
        .into_iter()
        .filter(|g| &g["client_id"] == client_id)
        .map(|g| g["grant_id"].clone())
        .collect()
}

#[tokio::test]
async fn delegator_pairing_is_refused_without_a_prompt_when_delegation_is_off() {
    let mut s = setup(Config::default()).await;
    let mut c = RemoteClient::new(&[&s.relay]).await;
    c.delegator = true;
    let r = s.remote.pair(&c.uri()).await;
    assert!(matches!(r, Err(RemoteError::DelegationDisabled)), "{r:?}");
    s.h.no_prompt().await;
    let v = c.recv().await;
    assert_eq!(v["method"], "remote.pairingRejected");
    assert!(s.h.provider.paired_clients().is_empty());

    let mut ordinary = RemoteClient::new(&[&s.relay]).await;
    pair(&mut s.h, &s.remote, &mut ordinary).await;
    let principal = json!({"kind": "web_origin", "origin": ORIGIN, "private": false});
    assert_eq!(
        ordinary
            .fails("remote.openDelegate", json!({ "principal": principal }))
            .await,
        "UNSUPPORTED_OPERATION"
    );
}

#[tokio::test]
async fn delegator_uri_with_another_value_is_refused() {
    let s = setup(delegating()).await;
    let c = RemoteClient::new(&[&s.relay]).await;
    let r = s.remote.pair(&format!("{}&delegator=true", c.uri())).await;
    assert!(matches!(r, Err(RemoteError::InvalidUri(_))), "{r:?}");
}

#[tokio::test]
async fn r25_delegator_pairing_states_the_trust_and_shows_the_sas() {
    let mut s = setup(delegating()).await;
    let mut c = RemoteClient::new(&[&s.relay]).await;
    c.delegator = true;
    let (paired, params, request) = pair(&mut s.h, &s.remote, &mut c).await;
    assert!(request.delegator);
    let shown = Prompt::RemotePairing {
        request: request.clone(),
        reply: tokio::sync::oneshot::channel().0,
    }
    .to_string();
    for statement in [
        "on behalf of websites",
        "trust the website identities it reports",
        "each website still needs its own permission",
        &request.sas,
    ] {
        assert!(shown.contains(statement), "{statement:?} not in {shown}");
    }
    assert_eq!(params["delegator"], true);
    assert!(paired.delegator);
    assert_eq!(s.h.provider.paired_clients(), vec![paired]);

    // An ordinary pairing: no statement and no `delegator`.
    let mut ordinary = RemoteClient::new(&[&s.relay]).await;
    let (paired, params, request) = pair(&mut s.h, &s.remote, &mut ordinary).await;
    assert!(!request.delegator && !paired.delegator);
    assert!(params.get("delegator").is_none(), "{params}");
    let shown = Prompt::RemotePairing {
        request,
        reply: tokio::sync::oneshot::channel().0,
    }
    .to_string();
    assert!(!shown.contains("on behalf of websites"), "{shown}");
}

#[tokio::test]
async fn r19_delegation_methods_on_an_ordinary_pairing() {
    let mut s = setup(delegating()).await;
    let mut c = RemoteClient::new(&[&s.relay]).await;
    pair(&mut s.h, &s.remote, &mut c).await;
    let principal = json!({"kind": "web_origin", "origin": ORIGIN, "private": false});
    for (method, params) in [
        ("remote.openDelegate", json!({ "principal": principal })),
        (
            "remote.delegated",
            json!({"delegate_id": "dg-1", "method": "session.getInfo", "params": {}}),
        ),
        ("remote.closeDelegate", json!({"delegate_id": "dg-1"})),
    ] {
        assert_eq!(c.fails(method, params).await, "UNSUPPORTED_OPERATION", "{method}");
    }
}

#[tokio::test]
async fn r20_an_origin_keeps_its_client_id() {
    let mut s = setup(delegating()).await;
    let (mut c, paired) = delegator(&mut s).await;
    let first = c.open_delegate(ORIGIN, false).await;
    let second = c.open_delegate(ORIGIN, false).await;
    let other = c.open_delegate(OTHER, false).await;
    assert_eq!(first["client_id"], second["client_id"]);
    assert_ne!(first["delegate_id"], second["delegate_id"]);
    assert_ne!(first["session_id"], second["session_id"]);
    assert_ne!(first["client_id"], other["client_id"]);
    assert_ne!(first["client_id"], json!(paired.client_id));
    c.ok("remote.closeDelegate", json!({"delegate_id": first["delegate_id"]}))
        .await;
    let again = c.open_delegate(ORIGIN, false).await;
    assert_eq!(again["client_id"], first["client_id"]);

    let info = c
        .delegated_ok(&second["delegate_id"], "session.getInfo", json!({}))
        .await;
    assert_eq!(info["session_id"], second["session_id"]);
    assert_eq!(info["client_id"], second["client_id"]);
    assert_eq!(info["grant_ids"], json!([]));
}

#[tokio::test]
async fn r21_a_private_principal_is_deleted_with_its_session() {
    let mut s = setup(delegating()).await;
    let (mut c, _) = delegator(&mut s).await;
    let (dg, private) = open(&mut c, ORIGIN, true).await;
    let (_, again) = open(&mut c, ORIGIN, true).await;
    let (_, public) = open(&mut c, ORIGIN, false).await;
    assert!(private != again && private != public);
    grant(&mut s.h, &mut c, &dg, &["balances:read"]).await;
    assert_eq!(grant_ids_of(&s.h.provider, &private).len(), 1);
    c.ok("remote.closeDelegate", json!({ "delegate_id": dg })).await;
    assert!(grant_ids_of(&s.h.provider, &private).is_empty());
    let (_, next) = open(&mut c, ORIGIN, true).await;
    assert_ne!(next, private);
}

#[tokio::test]
async fn r22_inner_transport_methods_are_refused() {
    let mut s = setup(delegating()).await;
    let (mut c, _) = delegator(&mut s).await;
    let (dg, _) = open(&mut c, ORIGIN, false).await;
    for method in ["remote.ping", "remote.unpair", "remote.openDelegate", "local.unpair"] {
        assert_eq!(
            c.delegated_fails(&dg, method, json!({})).await,
            "INVALID_ARGUMENT",
            "{method}"
        );
    }
    // the pairing is still there
    c.ok("remote.ping", json!({})).await;
    c.delegated_ok(&dg, "session.getInfo", json!({})).await;
}

#[tokio::test]
async fn r23_origins_that_are_not_web_origins_are_refused() {
    let mut s = setup(delegating()).await;
    let (mut c, _) = delegator(&mut s).await;
    let principal = |origin: &str| json!({"principal": {"kind": "web_origin", "origin": origin, "private": false}});
    for origin in [
        "file:///index.html",
        "null",
        "http://app.example",
        "http://192.168.1.2:8080",
        "https://app.example/",
        "https://app.example/path",
        "https://app.example?q",
        "https://",
        "chrome-extension://abcdefghijklmnop",
        "",
    ] {
        assert_eq!(
            c.fails("remote.openDelegate", principal(origin)).await,
            "INVALID_ARGUMENT",
            "{origin}"
        );
    }
    for origin in [
        "https://app.example:8443",
        "https://xn--bcher-kva.example",
        "http://localhost:3000",
        "http://127.0.0.1",
        "http://127.1.2.3:8080",
        "http://[::1]:8080",
    ] {
        assert!(
            c.request("remote.openDelegate", principal(origin)).await.is_ok(),
            "{origin}"
        );
    }
    let other_kind = json!({"principal": {"kind": "app", "origin": ORIGIN, "private": false}});
    assert_eq!(c.fails("remote.openDelegate", other_kind).await, "INVALID_ARGUMENT");
    let missing = json!({"principal": {"kind": "web_origin", "origin": ORIGIN}});
    assert_eq!(c.fails("remote.openDelegate", missing).await, "INVALID_ARGUMENT");
}

#[tokio::test]
async fn r24_a_grant_belongs_to_one_principal() {
    let mut s = setup(delegating()).await;
    let (mut c, _) = delegator(&mut s).await;
    let (a, _) = open(&mut c, ORIGIN, false).await;
    let (b, _) = open(&mut c, OTHER, false).await;
    grant(&mut s.h, &mut c, &a, &["balances:read"]).await;
    c.delegated_ok(&a, "account.getBalance", balance()).await;
    assert_eq!(
        c.delegated_fails(&b, "account.getBalance", balance()).await,
        "PERMISSION_REQUIRED"
    );
    assert_eq!(c.fails("account.getBalance", balance()).await, "PERMISSION_REQUIRED");

    // a grant of the delegator is not one of its principals
    let key = format!("k-{}", rand_suffix());
    let op = c
        .ok(
            "session.requestPermissions",
            json!({"scopes": ["balances:read"], "idempotency_key": key}),
        )
        .await;
    let backend = s.h.backend.clone();
    s.h.answer_permissions(|r| Some(as_requested(&backend, r))).await;
    assert_eq!(c.wait(op["operation_id"].as_str().unwrap()).await["state"], "completed");
    c.ok("account.getBalance", balance()).await;
    assert_eq!(
        c.delegated_fails(&b, "account.getBalance", balance()).await,
        "PERMISSION_REQUIRED"
    );
}

#[tokio::test]
async fn r27_prompts_show_the_origin_and_the_path() {
    let mut s = setup(delegating()).await;
    let (mut c, paired) = delegator(&mut s).await;
    let (dg, client_id) = open(&mut c, ORIGIN, false).await;
    let request = grant(&mut s.h, &mut c, &dg, &["wallets:read"]).await;
    let r = &request.requester;
    assert_eq!(json!(r.client_id), client_id);
    assert_eq!(r.claimed_name.as_str(), ORIGIN);
    assert_eq!(
        r.delegation,
        Some(Delegation {
            origin: ORIGIN.into(),
            private: false,
            via_client_id: paired.client_id.clone(),
            via_name: paired.claimed_name.clone(),
        })
    );
    let shown = request.to_string();
    assert!(shown.contains(ORIGIN), "{shown}");
    assert!(
        shown.contains("via \"Remote test client\" (claimed by the application, unverified"),
        "{shown}"
    );
    assert!(!shown.contains("private"), "{shown}");

    let (dg, _) = open(&mut c, OTHER, true).await;
    let request = grant(&mut s.h, &mut c, &dg, &["wallets:read"]).await;
    assert!(request.requester.delegation.as_ref().unwrap().private);
    assert!(request.to_string().contains("private browsing"), "{request}");
}

#[tokio::test]
async fn r30_events_of_a_principal_go_out_as_delegated_events() {
    let mut s = setup(delegating()).await;
    let (mut c, _) = delegator(&mut s).await;
    let (a, _) = open(&mut c, ORIGIN, false).await;
    let (b, _) = open(&mut c, OTHER, false).await;
    grant(&mut s.h, &mut c, &a, &["balances:read", "events:read"]).await;
    grant(&mut s.h, &mut c, &b, &["balances:read"]).await;
    c.delegated_events.clear();
    s.h.provider.notify(BackendEvent::BalanceChanged {
        account_id: Id("a-regtest-wpkh".into()),
    });
    let e = c.next_delegated_event().await;
    assert_eq!(e["delegate_id"], a);
    assert_eq!(e["event"]["event_type"], "account.balanceChanged");
    assert_eq!(e["event"]["account_id"], "a-regtest-wpkh");
    c.no_message().await;
    assert!(c.events.is_empty() && c.delegated_events.is_empty());

    // the Operation of a request of the principal
    let key = format!("k-{}", rand_suffix());
    let op = c
        .delegated_ok(
            &a,
            "session.requestPermissions",
            json!({"scopes": ["wallets:read"], "idempotency_key": key}),
        )
        .await;
    s.h.answer_permissions(|_| None).await;
    let e = c.next_delegated_event().await;
    assert_eq!(e["delegate_id"], a);
    assert_eq!(e["event"]["event_type"], "operation.stateChanged");
    assert_eq!(e["event"]["operation_id"], op["operation_id"]);
    assert!(c.events.is_empty());
}

#[tokio::test]
async fn r31_r32_delegated_sessions_are_limited_and_known() {
    let mut s = setup(delegating()).await;
    let (mut c, _) = delegator(&mut s).await;
    let mut open_ids = Vec::new();
    for i in 0..64 {
        let origin = if i % 2 == 0 { ORIGIN } else { OTHER };
        open_ids.push(c.open_delegate(origin, i % 3 == 0).await["delegate_id"].clone());
    }
    let principal = json!({"kind": "web_origin", "origin": ORIGIN, "private": false});
    assert_eq!(
        c.fails("remote.openDelegate", json!({ "principal": principal })).await,
        "RATE_LIMITED"
    );
    let closed = open_ids.pop().unwrap();
    c.ok("remote.closeDelegate", json!({ "delegate_id": closed })).await;
    c.open_delegate(ORIGIN, false).await;

    for dg in [closed, json!("dg-unknown")] {
        assert_eq!(
            c.delegated_fails(&dg, "session.getInfo", json!({})).await,
            "UNAUTHENTICATED"
        );
        assert_eq!(
            c.fails("remote.closeDelegate", json!({ "delegate_id": dg })).await,
            "UNAUTHENTICATED"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn unanswered_requests_are_limited_per_principal_and_per_pairing() {
    let probe = Probe::new();
    let (provider, prompts) = Provider::new(probe.clone(), delegating());
    let h = Harness::restart(probe.memory.clone(), provider, prompts).await;
    let relay = Relay::start().await;
    let remote = remote::start(h.provider.clone(), PROVIDER_ID, std::slice::from_ref(&relay.url)).unwrap();
    let mut s = Setup { h, relay, remote };
    let (mut c, _) = delegator(&mut s).await;
    let mut principals = Vec::new();
    for origin in [
        "https://a.example",
        "https://b.example",
        "https://c.example",
        "https://d.example",
    ] {
        let (dg, _) = open(&mut c, origin, false).await;
        grant(&mut s.h, &mut c, &dg, &["balances:read"]).await;
        principals.push(dg);
    }

    let _release = Release(probe.clone());
    probe.set_hold(true);
    let send = |dg: &Value| json!({"delegate_id": dg, "method": "account.getBalance", "params": balance()});
    c.send_request("remote.delegated", send(&principals[0])).await;
    while !probe.entered.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    for _ in 1..16 {
        c.send_request("remote.delegated", send(&principals[0])).await;
    }
    // 16 of one principal
    assert_eq!(
        c.delegated_fails(&principals[0], "account.getBalance", balance()).await,
        "RATE_LIMITED"
    );
    for dg in &principals[1..] {
        for _ in 0..16 {
            c.send_request("remote.delegated", send(dg)).await;
        }
    }
    // 64 of the pairing: the delegator's own request is refused too
    c.ok("remote.ping", json!({})).await;
    assert_eq!(c.fails("account.getBalance", balance()).await, "RATE_LIMITED");
    probe.set_hold(false);
    let mut answered = 0;
    while answered < 64 {
        let v = c.recv().await;
        assert!(v["result"].is_object(), "{v}");
        answered += 1;
    }
    c.delegated_ok(&principals[3], "account.getBalance", balance()).await;
}

#[tokio::test]
async fn prompts_are_limited_across_the_principals_of_a_delegator() {
    let config = Config {
        prompt_limit: RateLimit {
            max: 2,
            window: Duration::from_secs(60),
        },
        ..delegating()
    };
    let mut s = setup(config).await;
    let (mut c, _) = delegator(&mut s).await;
    let (a, _) = open(&mut c, ORIGIN, false).await;
    let (b, _) = open(&mut c, OTHER, false).await;
    assert_eq!(ask(&mut c, &a).await, None);
    assert_eq!(ask(&mut c, &b).await, None);
    // b is under its own limit, but the delegator's principals together are not
    assert_eq!(ask(&mut c, &b).await.as_deref(), Some("RATE_LIMITED"));
    let (third, _) = open(&mut c, "https://third.example", false).await;
    assert_eq!(ask(&mut c, &third).await.as_deref(), Some("RATE_LIMITED"));
    // the delegator's own prompts are counted for it alone
    let key = format!("k-{}", rand_suffix());
    let op = c
        .ok(
            "session.requestPermissions",
            json!({"scopes": ["wallets:read"], "idempotency_key": key}),
        )
        .await;
    assert_eq!(op["state"], "awaiting_approval");
}

#[tokio::test]
async fn r33_loopback_relays_are_accepted() {
    let mut s = setup(delegating()).await;
    let mut c = RemoteClient::new(&[&s.relay]).await;
    pair(&mut s.h, &s.remote, &mut c).await;
    let relays = json!([s.relay.url, "ws://127.0.0.2:1", "ws://[::1]:1", "ws://localhost:1"]);
    c.ok("remote.updateRelays", json!({ "relays": relays })).await;
    let refused = json!([s.relay.url, "ws://relay.example.com"]);
    assert_eq!(
        c.fails("remote.updateRelays", json!({ "relays": refused })).await,
        "INVALID_ARGUMENT"
    );

    let other = RemoteClient::new(&[&s.relay]).await;
    let uri = other.uri().replacen(
        "&name=",
        "&relay=ws%3A%2F%2F%5B%3A%3A1%5D%3A1&relay=ws%3A%2F%2F127.0.0.2%3A1&name=",
        1,
    );
    let answer = async {
        match s.h.next_prompt().await {
            Prompt::RemotePairing { request, reply } => {
                reply.send(false).unwrap();
                request
            }
            _ => panic!("expected a remote pairing prompt"),
        }
    };
    let (r, request) = tokio::join!(s.remote.pair(&uri), answer);
    assert!(matches!(r, Err(RemoteError::Refused)), "{r:?}");
    assert!(
        request.relays.contains(&"ws://[::1]:1".to_string()),
        "{:?}",
        request.relays
    );
    let bad = other
        .uri()
        .replacen("&name=", "&relay=ws%3A%2F%2Frelay.example.com&name=", 1);
    assert!(matches!(s.remote.pair(&bad).await, Err(RemoteError::InvalidUri(_))));
}

fn principal(client_id: &Value, origin: &str, private: bool) -> DelegatedPrincipal {
    DelegatedPrincipal {
        client_id: Id(client_id.as_str().unwrap().into()),
        origin: origin.into(),
        private,
    }
}

fn sorted(mut v: Vec<DelegatedPrincipal>) -> Vec<DelegatedPrincipal> {
    v.sort_by(|a, b| a.client_id.cmp(&b.client_id));
    v
}

/// Sends `remote.openDelegate` until the Provider answers, for a Provider that is connecting to its relays.
async fn open_when_answered(c: &mut RemoteClient, origin: &str) -> Value {
    let deadline = tokio::time::Instant::now() + common::remote::WAIT;
    let principal = json!({"kind": "web_origin", "origin": origin, "private": false});
    loop {
        c.send_request("remote.openDelegate", json!({ "principal": principal }))
            .await;
        if let Some(v) = c.recv_within(Duration::from_millis(300)).await {
            while c.recv_within(Duration::from_millis(300)).await.is_some() {}
            return v["result"].clone();
        }
        assert!(tokio::time::Instant::now() < deadline, "the Provider did not answer");
    }
}

#[tokio::test]
async fn the_host_lists_the_principals_of_a_delegator() {
    let mut s = setup(delegating()).await;
    let (mut c, paired) = delegator(&mut s).await;
    let (_, public) = open(&mut c, ORIGIN, false).await;
    let (_, private) = open(&mut c, OTHER, true).await;
    open(&mut c, ORIGIN, false).await;
    assert_eq!(
        sorted(s.h.provider.delegated_principals(paired.client_id.as_str())),
        sorted(vec![
            principal(&public, ORIGIN, false),
            principal(&private, OTHER, true)
        ])
    );
    // principals are not pairings
    let ids: Vec<Id> = s.h.provider.paired_clients().into_iter().map(|p| p.client_id).collect();
    assert_eq!(ids, vec![paired.client_id.clone()]);
    let mut ordinary = RemoteClient::new(&[&s.relay]).await;
    let (paired, _, _) = pair(&mut s.h, &s.remote, &mut ordinary).await;
    assert!(s.h.provider.delegated_principals(paired.client_id.as_str()).is_empty());
}

#[tokio::test]
async fn r28_revoking_an_origin_ends_its_sessions() {
    let mut s = setup(delegating()).await;
    let (mut c, paired) = delegator(&mut s).await;
    let first = c.open_delegate(ORIGIN, false).await;
    let second = c.open_delegate(ORIGIN, false).await;
    let (b, b_id) = open(&mut c, OTHER, false).await;
    grant(
        &mut s.h,
        &mut c,
        &first["delegate_id"],
        &["balances:read", "events:read"],
    )
    .await;
    grant(&mut s.h, &mut c, &b, &["balances:read"]).await;
    c.delegated_events.clear();
    let a_id = first["client_id"].as_str().unwrap();

    assert!(s.h.provider.revoke_delegated(a_id));
    let mut expired = Vec::new();
    for _ in 0..2 {
        let e = c.next_delegated_event().await;
        assert_eq!(e["event"]["event_type"], "session.expired", "{e}");
        expired.push((
            e["delegate_id"].to_string(),
            e["event"]["payload"]["session_id"].to_string(),
        ));
    }
    expired.sort();
    let mut opened: Vec<(String, String)> = [&first, &second]
        .iter()
        .map(|o| (o["delegate_id"].to_string(), o["session_id"].to_string()))
        .collect();
    opened.sort();
    assert_eq!(expired, opened);
    for dg in [&first["delegate_id"], &second["delegate_id"]] {
        assert_eq!(
            c.delegated_fails(dg, "session.getInfo", json!({})).await,
            "UNAUTHENTICATED"
        );
    }
    assert!(grant_ids_of(&s.h.provider, &first["client_id"]).is_empty());
    assert_eq!(
        s.h.provider.delegated_principals(paired.client_id.as_str()),
        vec![principal(&b_id, OTHER, false)]
    );
    c.delegated_ok(&b, "account.getBalance", balance()).await;
    // the origin starts again without its grants
    let (again, again_id) = open(&mut c, ORIGIN, false).await;
    assert_ne!(again_id, first["client_id"]);
    assert_eq!(
        c.delegated_fails(&again, "account.getBalance", balance()).await,
        "PERMISSION_REQUIRED"
    );
    assert!(!s.h.provider.revoke_delegated(a_id));
    assert!(!s.h.provider.revoke_delegated(paired.client_id.as_str()));
    c.ok("remote.ping", json!({})).await;
}

#[tokio::test]
async fn r29_unpairing_a_delegator_deletes_its_principals() {
    let mut s = setup(delegating()).await;
    let (mut c, paired) = delegator(&mut s).await;
    let (a, a_id) = open(&mut c, ORIGIN, false).await;
    grant(&mut s.h, &mut c, &a, &["balances:read"]).await;
    assert_eq!(c.ok("remote.unpair", json!({})).await, json!({"unpaired": true}));
    assert!(grant_ids_of(&s.h.provider, &a_id).is_empty());
    assert!(s.h.provider.delegated_principals(paired.client_id.as_str()).is_empty());

    // the same from the wallet
    let (mut c, paired) = delegator(&mut s).await;
    let (a, a_id) = open(&mut c, ORIGIN, false).await;
    grant(&mut s.h, &mut c, &a, &["balances:read"]).await;
    s.h.provider.unpair_client(paired.client_id.as_str());
    assert!(grant_ids_of(&s.h.provider, &a_id).is_empty());
    assert!(s.h.provider.delegated_principals(paired.client_id.as_str()).is_empty());
    assert!(s.h.provider.paired_clients().is_empty());
    c.send_request(
        "remote.delegated",
        json!({"delegate_id": a, "method": "session.getInfo", "params": {}}),
    )
    .await;
    c.no_message().await;
}

#[tokio::test]
async fn r20_a_public_principal_survives_a_restart_and_a_private_one_is_not_saved() {
    let mut s = setup(delegating()).await;
    let (mut c, paired) = delegator(&mut s).await;
    let (a, a_id) = open(&mut c, ORIGIN, false).await;
    grant(&mut s.h, &mut c, &a, &["balances:read"]).await;
    let (b, b_id) = open(&mut c, "https://private.example", true).await;
    grant(&mut s.h, &mut c, &b, &["balances:read"]).await;
    let snapshot = s.h.provider.save_state();
    let text = String::from_utf8(snapshot.clone()).unwrap();
    assert!(text.contains(ORIGIN) && text.contains(a_id.as_str().unwrap()));
    assert!(!text.contains("private.example"), "{text}");
    assert!(!text.contains(b_id.as_str().unwrap()), "{text}");
    let Setup { h, relay, remote } = s;
    drop(remote);
    drop(h);

    let backend = Arc::new(MemoryBackend::demo());
    let (provider, prompts) = Provider::with_state(backend.clone(), delegating(), &snapshot).unwrap();
    let h = Harness::restart(backend, provider, prompts).await;
    let _remote = remote::start(h.provider.clone(), PROVIDER_ID, std::slice::from_ref(&relay.url)).unwrap();
    assert_eq!(
        h.provider.delegated_principals(paired.client_id.as_str()),
        vec![principal(&a_id, ORIGIN, false)]
    );
    let ids: Vec<Id> = h.provider.paired_clients().into_iter().map(|p| p.client_id).collect();
    assert_eq!(ids, vec![paired.client_id.clone()]);
    let again = open_when_answered(&mut c, ORIGIN).await;
    assert_eq!(again["client_id"], a_id);
    c.delegated_ok(&again["delegate_id"], "account.getBalance", balance())
        .await;
    // delegated sessions are not saved
    assert_eq!(
        c.delegated_fails(&a, "session.getInfo", json!({})).await,
        "UNAUTHENTICATED"
    );
}

#[test]
fn a_snapshot_without_delegation_loads() {
    let key = "01".repeat(32);
    let snapshot = json!({
        "version": 1,
        "cursor_key": key,
        "clients": {"cl-old": {
            "info": {
                "client_id": "cl-old",
                "claimed_name": "Old application",
                "claimed_description": null,
                "paired_at": "2026-11-01T00:00:00Z",
                "last_connected_at": "2026-11-01T00:00:00Z",
                "peer": {"pid": null, "executable": null},
                "remote": {"client_key": key, "relays": ["wss://relay.example.com"]}
            },
            "secret": key,
            "remote": {"transport_key": key, "session_id": "ss-old", "relays": ["wss://relay.example.com"]}
        }},
        "grants": {},
        "operations": {},
        "idempotency": {},
        "reservations": {}
    });
    let backend = Arc::new(MemoryBackend::demo());
    let (provider, _prompts) =
        Provider::with_state(backend, Config::default(), snapshot.to_string().as_bytes()).unwrap();
    let clients = provider.paired_clients();
    assert_eq!(clients.len(), 1);
    assert!(!clients[0].delegator);
    assert!(provider.delegated_principals("cl-old").is_empty());
    let saved = String::from_utf8(provider.save_state()).unwrap();
    assert!(!saved.contains("delegat"), "{saved}");
}
