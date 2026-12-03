//! A relay and a REMOTE Client in one process, to try a Provider by hand and for the tests of the Java SDK.
//!
//! Usage: remote_peer [--expect-refusal]
//!
//! It prints one JSON object per line. First `{"uri": …}`: give the URI to the Provider, for example on the
//! standard input of `pwc-provider --relay <the relay of the URI>`. After the Provider's `remote.paired` it prints
//! `{"sas": …}`, calls `remote.ping`, `pwc.getCapabilities` and `session.getInfo`, prints `{"session": …}`, calls
//! `remote.unpair` and prints `{"done": true}`. With `--expect-refusal` it waits for `remote.pairingRejected`
//! instead and prints `{"rejected": true}`. It waits 60 seconds for the Provider's answer to the URI.

#[path = "../tests/common/mod.rs"]
mod common;

use std::time::Duration;

use common::remote::{Relay, RemoteClient};
use serde_json::json;

const PAIRING_WAIT: Duration = Duration::from_secs(60);

#[tokio::main]
async fn main() {
    let expect_refusal = match std::env::args().nth(1).as_deref() {
        None => false,
        Some("--expect-refusal") => true,
        Some(_) => {
            eprintln!("usage: remote_peer [--expect-refusal]");
            std::process::exit(2)
        }
    };
    let relay = Relay::start().await;
    let mut client = RemoteClient::new(&[&relay]).await;
    println!("{}", json!({"uri": client.uri(), "relay": relay.url}));
    if expect_refusal {
        let v = client.recv_within(PAIRING_WAIT).await.expect("an answer in time");
        assert_eq!(v["method"], "remote.pairingRejected", "{v}");
        println!("{}", json!({"rejected": true}));
        return;
    }
    client.paired_within(PAIRING_WAIT).await;
    println!("{}", json!({"sas": client.sas()}));
    client.ok("remote.ping", json!({})).await;
    client.ok("pwc.getCapabilities", json!({})).await;
    let session = client.ok("session.getInfo", json!({})).await;
    println!("{}", json!({ "session": session }));
    client.ok("remote.unpair", json!({})).await;
    println!("{}", json!({"done": true}));
}
