//! TASK-023: backend calls are made without the state lock and never run concurrently.

mod common;

use std::future::Future;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use common::probe::{Probe, Release};
use common::{Conn, Harness, WAIT};
use pwc_provider::backend::*;
use pwc_provider::provider::{Config, Provider};
use pwc_provider::types::Id;
use serde_json::{json, Value};

const ACCOUNT: &str = "a-regtest-wpkh";

async fn start() -> (Harness, Arc<Probe>) {
    let probe = Probe::new();
    let (provider, prompts) = Provider::new(probe.clone(), Config::default());
    let h = Harness::restart(probe.memory.clone(), provider, prompts).await;
    (h, probe)
}

/// Runs a synchronous host call, failing the test instead of hanging if it blocks.
async fn returns<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::time::timeout(WAIT, tokio::task::spawn_blocking(f))
        .await
        .expect("the call was blocked")
        .unwrap()
}

async fn within<T>(what: &str, f: impl Future<Output = T>) -> T {
    tokio::time::timeout(WAIT, f)
        .await
        .unwrap_or_else(|_| panic!("{what} was blocked"))
}

async fn balance(c: &mut Conn) -> Result<Value, Value> {
    within(
        "account.getBalance",
        c.request("account.getBalance", json!({ "account_id": ACCOUNT })),
    )
    .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_waiting_backend_call_holds_up_only_backend_requests() {
    let (mut h, probe) = start().await;
    let (mut a, _, _) = h.client(&["balances:read"]).await;
    let (_, b_id, b_secret) = h.client(&["wallets:read"]).await;
    probe.set_hold(true);
    let _release = Release(probe.clone());
    let waiting = a
        .send_request("account.getBalance", json!({ "account_id": ACCOUNT }))
        .await;
    within("the backend call", async {
        while !probe.entered.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;

    within("local.authenticate", h.login(&b_id, &b_secret)).await;
    let p = h.provider.clone();
    assert_eq!(returns(move || p.paired_clients()).await.len(), 2);
    let p = h.provider.clone();
    let grants = returns(move || p.grants()).await;
    let p = h.provider.clone();
    assert!(!returns(move || p.save_state()).await.is_empty());
    let p = h.provider.clone();
    returns(move || {
        p.notify(BackendEvent::BalanceChanged {
            account_id: Id(ACCOUNT.into()),
        })
    })
    .await;
    let p = h.provider.clone();
    let b_grant = grants.iter().find(|g| g["client_id"] == b_id.as_str()).unwrap()["grant_id"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(returns(move || p.revoke_grant(&b_grant)).await);

    probe.set_hold(false);
    let r = within("the held request", a.response(waiting)).await;
    assert!(r.get("result").is_some(), "{r}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn notify_from_inside_a_backend_call() {
    let (mut h, probe) = start().await;
    let (mut c, _, _) = h.client(&["balances:read", "events:read"]).await;
    probe.notify.set(Arc::downgrade(&h.provider)).unwrap();
    balance(&mut c).await.expect("the balance");
    let e = within("the event", c.next_event()).await;
    assert_eq!(e["event_type"], "account.balanceChanged");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn backend_calls_never_overlap() {
    let (mut h, probe) = start().await;
    let scopes = ["wallets:read", "balances:read", "utxos:read", "events:read"];
    let mut clients = Vec::new();
    for _ in 0..3 {
        clients.push(h.client(&scopes).await.0);
    }
    let mut tasks = Vec::new();
    for mut c in clients {
        tasks.push(tokio::spawn(async move {
            for _ in 0..10 {
                balance(&mut c).await.unwrap();
                within("utxo.list", c.ok("utxo.list", json!({ "account_id": ACCOUNT }))).await;
                within("wallet.list", c.ok("wallet.list", json!({}))).await;
            }
        }));
    }
    let p = h.provider.clone();
    let host = tokio::task::spawn_blocking(move || {
        for _ in 0..30 {
            p.notify(BackendEvent::BalanceChanged {
                account_id: Id(ACCOUNT.into()),
            });
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    for t in tasks {
        t.await.unwrap();
    }
    host.await.unwrap();
    assert_eq!(probe.max.load(Ordering::SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_backend_panic_is_answered() {
    let (mut h, probe) = start().await;
    let (mut c, _, _) = h.client(&["balances:read"]).await;
    probe.panic.store(true, Ordering::SeqCst);
    let e = balance(&mut c).await.expect_err("a panic");
    assert_eq!(e["code"], "INTERNAL_ERROR");
    probe.panic.store(false, Ordering::SeqCst);
    balance(&mut c).await.expect("served after the panic");
}
