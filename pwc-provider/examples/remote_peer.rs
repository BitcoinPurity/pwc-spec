//! A loopback relay (`pwc-loopback-relay`) and a REMOTE Client in one process, to try a Provider by hand and for
//! the tests of the Java SDK.
//!
//! Usage: remote_peer [--expect-refusal] [--relay URL]
//!
//! It prints one JSON object per line. First `{"uri": …}`: give the URI to the Provider, for example on the
//! standard input of `pwc-provider --relay <the relay of the URI>`. After the Provider's `remote.paired` it prints
//! `{"sas": …}`, calls `remote.ping`, `pwc.getCapabilities` and `session.getInfo`, prints `{"session": …}`, calls
//! `remote.unpair` and prints `{"done": true}`. With `--expect-refusal` it waits for `remote.pairingRejected`
//! instead and prints `{"rejected": true}`. It waits 60 seconds for the Provider's answer to the URI.
//!
//! With `--relay URL` the Client listens on that relay, for example a public one, and no relay is started here.

#[path = "../tests/common/mod.rs"]
mod common;

use std::time::Duration;

use common::remote::{Relay, RemoteClient};
use serde_json::json;

const PAIRING_WAIT: Duration = Duration::from_secs(60);

#[tokio::main]
async fn main() {
    let (mut expect_refusal, mut url) = (false, None);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--expect-refusal" => expect_refusal = true,
            "--relay" if args.len() > 0 => url = args.next(),
            _ => {
                eprintln!("usage: remote_peer [--expect-refusal] [--relay URL]");
                std::process::exit(2)
            }
        }
    }
    let own = match url {
        None => Some(Relay::start().await),
        Some(_) => None,
    };
    let url = url.unwrap_or_else(|| own.as_ref().unwrap().url.clone());
    let mut client = RemoteClient::new(&[]).await;
    client.relays = vec![url.clone()];
    client.reconnect().await;
    println!("{}", json!({"uri": client.uri(), "relay": url}));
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
