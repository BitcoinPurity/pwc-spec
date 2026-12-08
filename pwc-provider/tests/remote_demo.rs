//! The demo binary on the REMOTE transport: it pairs from a URI on its standard input, through the relays of
//! `--relay` or its own loopback relay. The binary also binds the LOCAL endpoint, with `--dir`, which is for macOS
//! and Linux.
#![cfg(unix)]

mod common;

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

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

/// The demo binary with `--approve auto`, its standard error read line by line.
struct Demo {
    child: Child,
    lines: mpsc::Receiver<String>,
    _dir: tempfile::TempDir,
}

impl Drop for Demo {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Demo {
    fn start(args: &[&str]) -> Demo {
        let dir = tempfile::tempdir().unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_pwc-provider"))
            .args(["--dir", dir.path().join("run").to_str().unwrap()])
            .args(["--approve", "auto", "--approve-delay-ms", "50"])
            .args(args)
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let (tx, lines) = mpsc::channel();
        let stderr = child.stderr.take().unwrap();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                let _ = tx.send(line);
            }
        });
        Demo {
            child,
            lines,
            _dir: dir,
        }
    }

    /// The rest of the first line of standard error that starts with `prefix`.
    fn line(&self, prefix: &str) -> String {
        loop {
            let line = self
                .lines
                .recv_timeout(Duration::from_secs(20))
                .expect("the line in time");
            if let Some(rest) = line.strip_prefix(prefix) {
                return rest.to_string();
            }
        }
    }

    fn send(&mut self, line: &str) {
        writeln!(self.child.stdin.as_mut().unwrap(), "{line}").unwrap();
    }
}

const LOOPBACK: &str = "pwc-provider runs a loopback relay at ";
const PAIRS: &str = "pwc-provider pairs through ";

#[tokio::test]
async fn the_demo_binary_serves_a_delegator_through_its_loopback_relay() {
    let mut demo = Demo::start(&["--loopback-relay-port", "0", "--delegation"]);
    let url = demo.line(LOOPBACK);
    assert!(url.starts_with("ws://127.0.0.1:"), "{url}");
    assert_eq!(demo.line(PAIRS), url);
    let mut c = RemoteClient::new(&[]).await;
    c.relays = vec![url.clone()];
    c.reconnect().await;
    c.delegator = true;
    demo.send(&c.uri());
    let paired = c.paired_within(Duration::from_secs(20)).await;
    assert_eq!(paired["relays"], json!([url]));
    assert_eq!(paired["delegator"], true);
    let opened = c.open_delegate("https://shop.example", false).await;
    let info = c
        .delegated_ok(&opened["delegate_id"], "session.getInfo", json!({}))
        .await;
    assert_eq!(info["session_id"], opened["session_id"]);
}

/// The TCP sockets in state LISTEN and the UDP sockets of a process, as `<table> <local address>` of
/// `/proc/<pid>/net/<table>`.
#[cfg(target_os = "linux")]
fn listeners(pid: u32) -> Vec<String> {
    let mut inodes = Vec::new();
    for fd in std::fs::read_dir(format!("/proc/{pid}/fd")).unwrap().flatten() {
        if let Ok(target) = std::fs::read_link(fd.path()) {
            if let Some(inode) = target.to_str().and_then(|t| t.strip_prefix("socket:[")) {
                inodes.push(inode.trim_end_matches(']').to_string());
            }
        }
    }
    let mut found = Vec::new();
    for table in ["tcp", "tcp6", "udp", "udp6"] {
        let content = std::fs::read_to_string(format!("/proc/{pid}/net/{table}")).unwrap_or_default();
        for line in content.lines().skip(1) {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let listening = table.starts_with("udp") || fields[3] == "0A";
            if listening && inodes.iter().any(|i| i == fields[9]) {
                found.push(format!("{table} {}", fields[1]));
            }
        }
    }
    found
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn the_demo_binary_listens_on_tcp_only_for_its_loopback_relay() {
    let relay = Relay::start().await;
    let demo = Demo::start(&["--relay", &relay.url]);
    demo.line(PAIRS);
    assert_eq!(listeners(demo.child.id()), Vec::<String>::new());

    let demo = Demo::start(&["--loopback-relay-port", "0"]);
    let url = demo.line(LOOPBACK);
    demo.line(PAIRS);
    let port: u16 = url.rsplit(':').next().unwrap().parse().unwrap();
    assert_eq!(listeners(demo.child.id()), vec![format!("tcp 0100007F:{port:04X}")]);
}

#[test]
fn the_demo_binary_stops_when_the_port_of_its_loopback_relay_is_taken() {
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port().to_string();
    let mut demo = Demo::start(&["--loopback-relay-port", &port]);
    let message = demo.line("pwc-provider: ");
    assert!(
        message.contains("loopback relay") && message.contains(&port),
        "{message}"
    );
    let deadline = Instant::now() + Duration::from_secs(20);
    let status = loop {
        if let Some(status) = demo.child.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < deadline, "the demo binary stops");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(!status.success());
}
