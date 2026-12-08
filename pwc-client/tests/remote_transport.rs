//! REMOTE client against the Provider and the ephemeral WebSocket relay used by its tests.
#[path = "../../pwc-provider/tests/common/remote.rs"]
mod fixture;
#[allow(dead_code)]
#[path = "../../pwc-provider/tests/common/schema.rs"]
mod schema;

use fixture::{Relay, RemoteClient};
use nostr::key::{Keys, PublicKey};
use pwc_client::{Error, ErrorCode, RemotePairing};
use pwc_provider::{
    memory::MemoryBackend,
    prompt::Prompt,
    provider::{Config, Provider},
};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

#[tokio::test]
async fn compare_wallet_display_call_core_change_relays_and_unpair() {
    let relay = Relay::with_auth().await;
    let replacement = Relay::recording().await;
    let urls = vec![relay.url.clone()];
    let (provider, mut prompts) = Provider::new(Arc::new(MemoryBackend::demo()), Config::default());
    let remote = pwc_provider::remote::start(provider, "wallet", &urls).unwrap();
    let pairing = RemotePairing::start("例 & App", &urls).await.unwrap();
    let uri = pairing.uri().to_owned();
    let approve = async {
        let Prompt::RemotePairing { request, reply } = prompts.recv().await.unwrap() else {
            panic!("wrong prompt");
        };
        assert_eq!(request.claimed_name.as_str(), "例 & App");
        reply.send(true).unwrap();
        request.sas
    };
    let (paired, sas, confirmation) = tokio::join!(remote.pair(&uri), approve, pairing.wait());
    let confirmation = confirmation.unwrap();
    assert_eq!(confirmation.sas(), sas);
    let client = confirmation.confirm(true).unwrap();
    assert_eq!(client.client_id(), paired.unwrap().client_id.as_str());
    assert_eq!(client.get_session_info().await.unwrap().session_id, client.session_id());
    client
        .remote_update_relays(vec![replacement.url.clone()])
        .await
        .unwrap();
    client.remote_ping().await.unwrap();
    // A large request must be fully reassembled to return a method error.
    assert!(
        matches!(client.request("unknown", json!({"large":"界".repeat(7000)})).await,
        Err(Error::Pwc(ref e)) if e.code == ErrorCode::UnsupportedMethod)
    );
    client.unpair().await.unwrap();
    assert_eq!(client.remote_ping().await, Err(Error::ConnectionClosed));
    assert!(replacement.events().len() >= 4);
}

struct Offer {
    pairing: RemotePairing,
    secret: String,
    key: PublicKey,
}

async fn offer(relay: &Relay) -> Offer {
    let pairing = RemotePairing::start("example", std::slice::from_ref(&relay.url))
        .await
        .unwrap();
    let (key, query) = pairing
        .uri()
        .strip_prefix("pwc-remote://")
        .unwrap()
        .split_once('?')
        .unwrap();
    let key = PublicKey::from_hex(key).unwrap();
    let secret = query
        .split('&')
        .find_map(|s| s.strip_prefix("secret="))
        .unwrap()
        .to_owned();
    Offer { pairing, secret, key }
}

fn paired(secret: &str, relay: &Relay) -> Value {
    json!({"jsonrpc":"2.0","method":"remote.paired","params":{
        "secret":secret,"client_id":"c","session_id":"s","pwc_version":"0.2.1","provider_id":"wallet",
        "provider":{"name":"wallet","version":"1"},"relays":[relay.url],"max_message_bytes":1048576
    }})
}

async fn deliver(relay: &Relay, from: &Keys, to: &PublicKey, v: Value) {
    let event = RemoteClient::event_from(from, to, &v.to_string(), fixture::now());
    publish_event(relay, &event).await;
}

async fn publish_event(relay: &Relay, event: &nostr::event::Event) {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::{connect_async, tungstenite::Message};
    let (mut ws, _) = connect_async(&relay.url).await.unwrap();
    ws.send(Message::Text(json!(["EVENT", event]).to_string().into()))
        .await
        .unwrap();
    let ok = ws.next().await.unwrap().unwrap();
    assert_eq!(serde_json::from_str::<Value>(ok.to_text().unwrap()).unwrap()[2], true);
}

#[tokio::test]
async fn wrong_secret_ignored_first_valid_author_pinned_and_relays_changed() {
    let relay = Relay::start().await;
    let replacement = Relay::recording().await;
    let o = offer(&relay).await;
    let (first, other) = (Keys::generate(), Keys::generate());
    deliver(&relay, &other, &o.key, paired("wrong", &relay)).await;
    deliver(&relay, &first, &o.key, paired(&o.secret, &relay)).await;
    deliver(&relay, &other, &o.key, paired(&o.secret, &relay)).await;
    let confirmation = o.pairing.wait().await.unwrap();
    let c = std::thread::spawn(move || confirmation.confirm(true))
        .join()
        .unwrap()
        .unwrap();
    let change = |url: &str| json!({"jsonrpc":"2.0","method":"remote.relaysChanged","params":{"relays":[url]}});
    deliver(&relay, &first, &o.key, change(&replacement.url)).await;
    deliver(&relay, &other, &o.key, change(&relay.url)).await;
    // The event following both notifications shows that the reader processed them.
    let stream = c.subscribe_events();
    deliver(
        &relay,
        &first,
        &o.key,
        json!({"jsonrpc":"2.0","method":"pwc.event","params":{
            "event_id":"ev-1","event_type":"wallet.changed","occurred_at":"2026-01-01T00:00:00Z","payload":{}
        }}),
    )
    .await;
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(5), stream.next())
            .await
            .unwrap()
            .unwrap()
            .event_id,
        "ev-1"
    );
    let client = c.clone();
    let ping = tokio::spawn(async move { client.remote_ping().await });
    let event = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(e) = replacement.events().first() {
                break e.clone();
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(event["tags"][0][1], first.public_key().to_hex());
    let req = nostr::nips::nip44::decrypt(first.secret_key(), &o.key, event["content"].as_str().unwrap()).unwrap();
    let req: Value = serde_json::from_str(&req).unwrap();
    deliver(
        &relay,
        &first,
        &o.key,
        json!({"jsonrpc":"2.0","id":req["id"],"result":{}}),
    )
    .await;
    ping.await.unwrap().unwrap();
    tokio::time::pause();
    assert!(matches!(c.remote_ping().await, Err(Error::Pwc(ref e)) if e.code == ErrorCode::ProviderUnavailable));
}

#[tokio::test]
async fn mismatch_refusal_and_expired_invitation_send_no_rpc() {
    let relay = Relay::recording().await;
    let peer = Keys::generate();
    let o = offer(&relay).await;
    deliver(&relay, &peer, &o.key, paired(&o.secret, &relay)).await;
    assert!(matches!(
        o.pairing.wait().await.unwrap().confirm(false),
        Err(Error::ProviderAuthFailed)
    ));
    let refused = offer(&relay).await;
    assert_ne!(refused.key, o.key);
    deliver(
        &relay,
        &peer,
        &refused.key,
        json!({"jsonrpc":"2.0","method":"remote.pairingRejected",
        "params":{"secret":refused.secret}}),
    )
    .await;
    assert!(matches!(refused.pairing.wait().await, Err(Error::Pwc(ref e)) if e.code == ErrorCode::UserRejected));
    let expired = offer(&relay).await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(601)).await;
    assert!(matches!(expired.pairing.wait().await, Err(Error::Timeout)));
    assert_eq!(relay.events().len(), 2);
}

#[tokio::test]
async fn persistent_session_survives_application_restart_and_unpair_deletes_key() {
    use pwc_client::RemotePairingStore;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    const KEY: [u8; 32] = [82; 32]; // test fixture in place of a platform keychain
    const CHILD_DIR: &str = "PWC_TEST_RESTORE_DIRECTORY";
    if let Some(path) = std::env::var_os(CHILD_DIR) {
        let store = RemotePairingStore::new(path, &KEY);
        let client = store.restore().await.unwrap();
        let info = client.get_session_info().await.unwrap();
        assert_eq!(info.client_id, std::env::var("PWC_TEST_CLIENT_ID").unwrap());
        assert_eq!(info.session_id, std::env::var("PWC_TEST_SESSION_ID").unwrap());
        client.remote_ping().await.unwrap();
        client.unpair().await.unwrap();
        assert!(matches!(store.restore().await, Err(Error::NotPaired)));
        return;
    }

    let parent = tempfile::tempdir().unwrap();
    let dir = parent.path().join("wallet");
    let store = RemotePairingStore::new(&dir, &KEY);
    let provider_relay = Relay::with_auth().await;
    let original = Relay::start().await;
    let replacement = Relay::with_auth().await;
    let (provider, mut prompts) = Provider::new(Arc::new(MemoryBackend::demo()), Config::default());
    let wallet = pwc_provider::remote::start(provider, "wallet", std::slice::from_ref(&provider_relay.url)).unwrap();
    let pairing = RemotePairing::start("restart", std::slice::from_ref(&original.url))
        .await
        .unwrap();
    let uri = pairing.uri().to_owned();
    let approve = async {
        let Prompt::RemotePairing { request, reply } = prompts.recv().await.unwrap() else {
            panic!("wrong prompt")
        };
        reply.send(true).unwrap();
        request.sas
    };
    let (wallet_pairing, sas, confirmed) = tokio::join!(wallet.pair(&uri), approve, pairing.wait());
    let confirmed = confirmed.unwrap();
    assert_eq!(confirmed.sas(), sas);
    assert!(!dir.exists());
    let client = confirmed.confirm_persisted(true, &store).unwrap();
    assert_eq!(wallet_pairing.unwrap().client_id.as_str(), client.client_id());
    // A second process or handle must never replace or resurrect an open pairing.
    assert!(matches!(store.restore().await, Err(Error::Io(_))));
    assert!(store.forget().is_err());
    client
        .remote_update_relays(vec![replacement.url.clone()])
        .await
        .unwrap();
    drop(original);
    let (client_id, session_id) = (client.client_id(), client.session_id());
    drop(client);

    assert_eq!(fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
    let path = dir.join("pairing");
    assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    let bytes = fs::read(&path).unwrap();
    assert!(!bytes.windows(session_id.len()).any(|w| w == session_id.as_bytes()));
    assert!(RemotePairingStore::new(&dir, &[0; 32]).restore().await.is_err());
    let mut modified = bytes.clone();
    *modified.last_mut().unwrap() ^= 1;
    fs::write(&path, &modified).unwrap();
    assert!(matches!(store.restore().await, Err(Error::Io(_))));
    assert_eq!(fs::read(&path).unwrap(), modified);
    fs::write(&path, bytes).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(matches!(store.restore().await, Err(Error::Io(_))));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();

    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "persistent_session_survives_application_restart_and_unpair_deletes_key",
        ])
        .env(CHILD_DIR, &dir)
        .env("PWC_TEST_CLIENT_ID", client_id)
        .env("PWC_TEST_SESSION_ID", session_id)
        .spawn()
        .unwrap();
    let status = tokio::task::spawn_blocking(move || {
        let mut child = child;
        child.wait().unwrap()
    })
    .await
    .unwrap();
    assert!(status.success());
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    assert!(matches!(store.restore().await, Err(Error::NotPaired)));
}

#[tokio::test]
async fn mismatch_creates_no_record_and_symlink_store_is_refused() {
    use pwc_client::RemotePairingStore;
    let parent = tempfile::tempdir().unwrap();
    let path = parent.path().join("record");
    let store = RemotePairingStore::new(&path, &[93; 32]);
    let relay = Relay::start().await;
    let o = offer(&relay).await;
    deliver(&relay, &Keys::generate(), &o.key, paired(&o.secret, &relay)).await;
    assert!(matches!(
        o.pairing.wait().await.unwrap().confirm_persisted(false, &store),
        Err(Error::ProviderAuthFailed)
    ));
    assert!(!path.exists());
    let target = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(target.path(), &path).unwrap();
    let o = offer(&relay).await;
    deliver(&relay, &Keys::generate(), &o.key, paired(&o.secret, &relay)).await;
    assert!(matches!(
        o.pairing.wait().await.unwrap().confirm_persisted(true, &store),
        Err(Error::Io(_))
    ));
    assert_eq!(std::fs::read_dir(target.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn restored_pairing_keeps_relay_changes_and_replay_window() {
    use pwc_client::RemotePairingStore;
    let dir = tempfile::tempdir().unwrap();
    let store = RemotePairingStore::new(dir.path().join("slot"), &[86; 32]);
    let client_relay = Relay::start().await;
    let old = Relay::start().await;
    let current = Relay::recording().await;
    let o = offer(&client_relay).await;
    let peer = Keys::generate();
    deliver(&client_relay, &peer, &o.key, paired(&o.secret, &old)).await;
    let client = o.pairing.wait().await.unwrap().confirm_persisted(true, &store).unwrap();
    let change = |url: &str| json!({"jsonrpc":"2.0","method":"remote.relaysChanged","params":{"relays":[url]}});
    let previous = RemoteClient::event_from(&peer, &o.key, &change(&old.url).to_string(), fixture::now());
    publish_event(&client_relay, &previous).await;
    deliver(&client_relay, &peer, &o.key, change(&current.url)).await;
    let marker = |id: &str| {
        json!({"jsonrpc":"2.0","method":"pwc.event","params":{
            "event_id":id,"event_type":"wallet.changed","occurred_at":"2026-01-01T00:00:00Z","payload":{}
        }})
    };
    let stream = client.subscribe_events();
    deliver(&client_relay, &peer, &o.key, marker("first")).await;
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(5), stream.next())
            .await
            .unwrap()
            .unwrap()
            .event_id,
        "first"
    );
    client.close().await;
    let receive = |index: usize| {
        let (current, peer, recipient) = (&current, &peer, o.key);
        async move {
            tokio::time::timeout(Duration::from_secs(5), async {
                loop {
                    if let Some(event) = current.events().get(index) {
                        let bytes = nostr::nips::nip44::decrypt(
                            peer.secret_key(),
                            &recipient,
                            event["content"].as_str().unwrap(),
                        )
                        .unwrap();
                        break serde_json::from_str::<Value>(&bytes).unwrap();
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap()
        }
    };
    let verify = async {
        let rpc = receive(0).await;
        assert_eq!(rpc["method"], "session.getInfo");
        deliver(
            &client_relay,
            &peer,
            &o.key,
            json!({"jsonrpc":"2.0","id":rpc["id"],"result":{
                "client_id":"c","session_id":"s","grant_ids":[],"created_at":"2026-01-01T00:00:00Z"
            }}),
        )
        .await;
    };
    let (restored, ()) = tokio::join!(store.restore(), verify);
    let restored = restored.unwrap();
    let stream = restored.subscribe_events();
    publish_event(&client_relay, &previous).await;
    deliver(&client_relay, &peer, &o.key, marker("second")).await;
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(5), stream.next())
            .await
            .unwrap()
            .unwrap()
            .event_id,
        "second"
    );
    let request = tokio::spawn({
        let c = restored.clone();
        async move { c.unpair().await }
    });
    let rpc = receive(1).await; // Replaying the old notification must not move the request to the old relay.
    assert_eq!(rpc["method"], "remote.unpair");
    request.abort();
    assert!(request.await.unwrap_err().is_cancelled());
    deliver(
        &client_relay,
        &peer,
        &o.key,
        json!({"jsonrpc":"2.0","id":rpc["id"],"result":{"unpaired":true}}),
    )
    .await;
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(5), stream.next())
            .await
            .unwrap(),
        Err(Error::ConnectionClosed)
    );
    assert!(matches!(store.restore().await, Err(Error::NotPaired)));
}
