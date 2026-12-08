//! The demo binary on the REMOTE transport: it pairs from a URI on its standard input. The binary also binds
//! the LOCAL endpoint, with `--dir`, which is for macOS and Linux.
#![cfg(unix)]

mod common;

use std::io::Write;
use std::process::{Command, Stdio};
use std::time::Duration;

use common::remote::{Relay, RemoteClient};
use serde_json::json;

#[tokio::test]
async fn the_demo_binary_pairs_from_a_uri_on_standard_input() {
    let dir = tempfile::tempdir().unwrap();
    let relay = Relay::start().await;
    let mut provider = Command::new(env!("CARGO_BIN_EXE_pwc-provider"))
        .args(["--dir", dir.path().join("run").to_str().unwrap()])
        .args(["--approve", "auto", "--approve-delay-ms", "50"])
        .args(["--relay", &relay.url])
        .stdin(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut c = RemoteClient::new(&[&relay]).await;
    let mut stdin = provider.stdin.take().unwrap();
    writeln!(stdin, "{}", c.uri()).unwrap();
    let paired = c.paired_within(Duration::from_secs(20)).await;
    assert_eq!(paired["provider_id"], "pwc-provider");
    assert_eq!(paired["relays"], json!([relay.url]));

    assert_eq!(c.ok("remote.ping", json!({})).await, json!({}));
    let op = c
        .ok(
            "session.requestPermissions",
            json!({"scopes": ["wallets:read"], "idempotency_key": "demo-1"}),
        )
        .await;
    let done = c.wait(op["operation_id"].as_str().unwrap()).await;
    assert_eq!(done["state"], "completed", "{done}");
    let wallets = c.ok("wallet.list", json!({})).await;
    assert_eq!(wallets["wallets"].as_array().unwrap().len(), 2);
    assert_eq!(c.ok("remote.unpair", json!({})).await, json!({"unpaired": true}));

    provider.kill().unwrap();
    let _ = provider.wait();
}

#[tokio::test]
async fn the_demo_binary_serves_a_delegator_with_delegation() {
    let dir = tempfile::tempdir().unwrap();
    let relay = Relay::start().await;
    let mut provider = Command::new(env!("CARGO_BIN_EXE_pwc-provider"))
        .args(["--dir", dir.path().join("run").to_str().unwrap()])
        .args(["--approve", "auto", "--approve-delay-ms", "50", "--delegation"])
        .args(["--relay", &relay.url])
        .stdin(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut c = RemoteClient::new(&[&relay]).await;
    c.delegator = true;
    let mut stdin = provider.stdin.take().unwrap();
    writeln!(stdin, "{}", c.uri()).unwrap();
    let paired = c.paired_within(Duration::from_secs(20)).await;
    assert_eq!(paired["delegator"], true);
    let opened = c.open_delegate("https://shop.example", false).await;
    let info = c
        .delegated_ok(&opened["delegate_id"], "session.getInfo", json!({}))
        .await;
    assert_eq!(info["session_id"], opened["session_id"]);

    provider.kill().unwrap();
    let _ = provider.wait();
}
