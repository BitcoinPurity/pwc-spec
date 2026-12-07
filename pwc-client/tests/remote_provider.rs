//! TASK-CLIENT-008: the Client side of REMOTE end to end against the Rust Provider of `pwc-provider/`, its
//! in-memory wallet and the relay of its tests.

mod common;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::remote::Relay;
use pwc_client::*;
use pwc_provider::backend::{BackendEvent, WalletBackend};
use pwc_provider::memory::MemoryBackend;
use pwc_provider::prompt::{GrantChoice, Prompt};
use pwc_provider::provider::{Config, Provider};
use pwc_provider::remote::{Remote, RemoteError};
use pwc_provider::types::{Id, Network};

const WAIT: Duration = Duration::from_secs(20);
const PROVIDER_ID: &str = "puritywallet";
const ACCOUNT: &str = "a-regtest-wpkh";
const SCOPES: [&str; 9] = [
    "wallets:read",
    "balances:read",
    "addresses:read",
    "utxos:read",
    "transactions:read",
    "psbt:create",
    "psbt:sign",
    "transactions:broadcast",
    "events:read",
];

struct Wallet {
    relay: Relay,
    provider: Arc<Provider>,
    backend: Arc<MemoryBackend>,
    /// The REMOTE transport; `None` while the wallet is closed.
    remote: Option<Remote>,
    /// The SAS of the pairing prompts, and what the User answers to them.
    sas: Arc<Mutex<Vec<String>>>,
    approve_pairing: Arc<AtomicBool>,
    /// The permission prompts shown.
    permission_prompts: Arc<Mutex<usize>>,
    user: tokio::task::JoinHandle<()>,
    dir: tempfile::TempDir,
}

impl Drop for Wallet {
    fn drop(&mut self) {
        self.user.abort();
    }
}

impl Wallet {
    fn open(&mut self) {
        let relays = std::slice::from_ref(&self.relay.url);
        self.remote = Some(pwc_provider::remote::start(self.provider.clone(), PROVIDER_ID, relays).unwrap());
    }

    fn store(&self) -> Arc<dyn RemotePairingStore> {
        Arc::new(FileRemotePairingStore::new(self.dir.path().join("pairings")))
    }
}

async fn start() -> Wallet {
    let backend = Arc::new(MemoryBackend::demo());
    let (provider, mut prompts) = Provider::new(backend.clone(), Config::default());
    let sas = Arc::new(Mutex::new(Vec::new()));
    let approve_pairing = Arc::new(AtomicBool::new(true));
    let permission_prompts = Arc::new(Mutex::new(0));
    let user = tokio::spawn({
        let (backend, sas, approve, shown) = (
            backend.clone(),
            sas.clone(),
            approve_pairing.clone(),
            permission_prompts.clone(),
        );
        async move {
            while let Some(prompt) = prompts.recv().await {
                // The User takes a moment, so that an Operation is seen waiting before it ends.
                tokio::time::sleep(Duration::from_millis(200)).await;
                match prompt {
                    Prompt::RemotePairing { request, reply } => {
                        sas.lock().unwrap().push(request.sas);
                        let _ = reply.send(approve.load(Ordering::SeqCst));
                    }
                    Prompt::Pairing { reply, .. }
                    | Prompt::SignPsbt { reply, .. }
                    | Prompt::SignMessage { reply, .. } => {
                        let _ = reply.send(true);
                    }
                    Prompt::Permissions { request, reply } => {
                        *shown.lock().unwrap() += 1;
                        let network = request.network.clone().unwrap_or_else(|| Network("regtest".into()));
                        let wallets = backend.wallets().into_iter().filter(|w| w.network == network.as_str());
                        let _ = reply.send(Some(GrantChoice {
                            wallet_ids: wallets.map(|w| w.wallet_id).collect(),
                            network,
                            scopes: request.scopes.clone(),
                            account_ids: Vec::new(),
                            expires_at: request.expires_at,
                            constraints: request.constraints.clone(),
                        }));
                    }
                }
            }
        }
    });
    let mut wallet = Wallet {
        relay: Relay::start().await,
        provider,
        backend,
        remote: None,
        sas,
        approve_pairing,
        permission_prompts,
        user,
        dir: tempfile::tempdir().unwrap(),
    };
    wallet.open();
    wallet
}

/// Pairs as an application does: shows the URI, compares the SAS with the wallet's prompt, confirms.
async fn pair(wallet: &Wallet, store: Arc<dyn RemotePairingStore>) -> Client {
    let offer = RemoteOffer::open("Test App", vec![wallet.relay.url.clone()])
        .await
        .unwrap();
    let uri = offer.uri();
    let (paired, answer) = tokio::join!(wallet.remote.as_ref().unwrap().pair(&uri), offer.wait());
    let (paired, answer) = (paired.unwrap(), answer.unwrap());
    assert_eq!(Some(&answer.sas), wallet.sas.lock().unwrap().last());
    assert_eq!(
        (answer.provider_id.as_str(), answer.pwc_version.as_str()),
        (PROVIDER_ID, "0.2.1")
    );
    assert_eq!(paired.claimed_name.as_str(), "Test App");
    let client = offer.confirm(store).await.unwrap();
    assert_eq!(client.client_id(), paired.client_id.as_str());
    client
}

fn permissions(key: &str) -> RequestPermissionsParams {
    RequestPermissionsParams {
        scopes: SCOPES.iter().map(|s| s.to_string()).collect(),
        network: None,
        wallet_ids: None,
        account_ids: None,
        expires_at: None,
        constraints: None,
        idempotency_key: key.into(),
    }
}

async fn grant(client: &Client) {
    let op = client
        .request_permissions(permissions(&idempotency_key()))
        .await
        .unwrap();
    assert_eq!(op.state, OperationState::AwaitingApproval);
    let grants = client
        .wait_operation(&op.operation_id, WAIT)
        .await
        .unwrap()
        .permissions_result()
        .unwrap();
    assert_eq!(grants[0].scopes.len(), SCOPES.len());
}

fn code<T: std::fmt::Debug>(result: Result<T, Error>) -> ErrorCode {
    match result {
        Err(Error::Pwc(e)) => e.code,
        other => panic!("expected a PwcError, got {other:?}"),
    }
}

#[tokio::test]
async fn pair_connect_again_and_pay() {
    let wallet = start().await;
    let store = wallet.store();
    assert!(matches!(
        Client::connect_remote(PROVIDER_ID, store.clone()).await,
        Err(Error::NotPaired)
    ));
    let paired = pair(&wallet, store.clone()).await;
    assert_eq!(paired.get_session_info().await.unwrap().session_id, paired.session_id());
    paired.close().await;

    // after a restart of the application: the pairing of the store, without pairing again
    let client = Client::connect_remote(PROVIDER_ID, store).await.unwrap();
    assert_eq!(
        (client.client_id(), client.session_id()),
        (paired.client_id(), paired.session_id())
    );
    assert_eq!(client.hello().provider.name, "PWC Provider");
    client.ping().await.unwrap();
    let caps = client.get_capabilities().await.unwrap();
    assert_eq!(caps.methods.len(), 24);
    assert_eq!(code(client.list_wallets().await), ErrorCode::PermissionRequired);
    grant(&client).await;

    let balance = client.get_balance(ACCOUNT).await.unwrap();
    assert_eq!(balance.confirmed_sats, 1_500_000);
    assert_eq!(client.list_all_utxos(ACCOUNT).await.unwrap().len(), 2);

    let to = client.get_receive_address("a-regtest-pkh").await.unwrap().address;
    let op = client
        .create_psbt(CreatePsbtParams {
            account_id: ACCOUNT.into(),
            outputs: vec![Payment {
                address: to,
                amount_sats: 300_000,
            }],
            fee_policy: FeePolicy::Rate { sat_per_kvb: 2000 },
            selected_utxos: None,
            replaceable: None,
            idempotency_key: idempotency_key(),
        })
        .await
        .unwrap();
    let created = client
        .wait_operation(&op.operation_id, WAIT)
        .await
        .unwrap()
        .create_psbt_result()
        .unwrap();

    let events = client.subscribe_events();
    let op = client
        .sign_psbt(SignPsbtParams {
            account_id: ACCOUNT.into(),
            psbt: created.psbt,
            input_indexes: None,
            idempotency_key: idempotency_key(),
        })
        .await
        .unwrap();
    assert_eq!(op.state, OperationState::AwaitingApproval);
    let start = Instant::now();
    let signed = client
        .wait_operation(&op.operation_id, WAIT)
        .await
        .unwrap()
        .sign_psbt_result()
        .unwrap();
    // Approval takes 200 ms; ending well inside the polling interval of 5 seconds shows the event woke the wait.
    assert!(start.elapsed() < Duration::from_secs(3), "{:?}", start.elapsed());
    let event = tokio::time::timeout(WAIT, events.next()).await.unwrap().unwrap();
    assert_eq!(event.event_type, "operation.stateChanged");
    assert_eq!(event.operation_id.as_deref(), Some(op.operation_id.as_str()));

    let done = client.finalize_psbt(&signed.psbt).await.unwrap();
    let op = client
        .broadcast_transaction(ACCOUNT, &done.raw_transaction.unwrap(), &idempotency_key())
        .await
        .unwrap();
    let txid = client
        .wait_operation(&op.operation_id, WAIT)
        .await
        .unwrap()
        .broadcast_result()
        .unwrap();
    assert_eq!(Some(&txid), done.txid.as_ref());
    let tx = client.get_transaction(ACCOUNT, &txid).await.unwrap();
    assert_eq!(tx.net_change_sats, -(300_000 + created.fee_sats as i64));

    // a change in the wallet arrives as an event
    let account = Id(ACCOUNT.into());
    wallet.backend.receive(&account, 50_000, 0);
    wallet
        .provider
        .notify(BackendEvent::BalanceChanged { account_id: account });
    loop {
        let event = tokio::time::timeout(WAIT, events.next()).await.unwrap().unwrap();
        if event.event_type == "account.balanceChanged" {
            break;
        }
    }
    assert_eq!(client.get_balance(ACCOUNT).await.unwrap().pending_external_sats, 50_000);
}

#[tokio::test]
async fn a_pairing_the_user_refuses() {
    let wallet = start().await;
    wallet.approve_pairing.store(false, Ordering::SeqCst);
    let offer = RemoteOffer::open("Test App", vec![wallet.relay.url.clone()])
        .await
        .unwrap();
    let uri = offer.uri();
    let (refused, answer) = tokio::join!(wallet.remote.as_ref().unwrap().pair(&uri), offer.wait());
    assert!(matches!(refused, Err(RemoteError::Refused)));
    assert_eq!(code(answer), ErrorCode::UserRejected);
    let store = wallet.store();
    assert_eq!(offer.confirm(store.clone()).await.err(), Some(Error::ConnectionClosed));
    assert_eq!(store.load(PROVIDER_ID).unwrap(), None);
}

#[tokio::test]
async fn r12_a_request_lost_while_the_wallet_is_closed_gives_one_operation() {
    let mut wallet = start().await;
    let client = pair(&wallet, wallet.store()).await;
    client.ping().await.unwrap();

    wallet.remote = None;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let key = idempotency_key();
    let lost = tokio::spawn({
        let (client, key) = (client.clone(), key.clone());
        async move { client.request_permissions(permissions(&key)).await }
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(31)).await;
    tokio::time::resume();
    assert_eq!(code(lost.await.unwrap()), ErrorCode::ProviderUnavailable);

    // the User opens the wallet; the application retries with the same key
    wallet.open();
    tokio::time::sleep(Duration::from_millis(500)).await;
    client.ping().await.unwrap();
    let first = client.request_permissions(permissions(&key)).await.unwrap();
    let again = client.request_permissions(permissions(&key)).await.unwrap();
    assert_eq!(first.operation_id, again.operation_id);
    client.wait_operation(&first.operation_id, WAIT).await.unwrap();
    assert_eq!(*wallet.permission_prompts.lock().unwrap(), 1);
}

#[tokio::test]
async fn update_relays_moves_the_providers_messages() {
    let wallet = start().await;
    let store = wallet.store();
    let client = pair(&wallet, store.clone()).await;
    let other = Relay::start().await;
    client.update_relays(vec![other.url.clone()]).await.unwrap();

    assert_eq!(store.load(PROVIDER_ID).unwrap().unwrap().relays, [other.url.as_str()]);
    let known = wallet.provider.paired_clients().remove(0).remote.unwrap();
    assert_eq!(known.relays, [other.url.as_str()]);
    let before = other.events().len();
    client.ping().await.unwrap();
    assert_eq!(
        other.events().len(),
        before + 1,
        "the answer came through the new relay"
    );

    // also after a restart of the application
    client.close().await;
    let again = Client::connect_remote(PROVIDER_ID, store).await.unwrap();
    again.ping().await.unwrap();
}

#[tokio::test]
async fn a_lost_relay_connection_is_made_again() {
    let wallet = start().await;
    let client = pair(&wallet, wallet.store()).await;
    client.ping().await.unwrap();
    wallet.relay.drop_connections();
    // both sides connect again after one second
    tokio::time::sleep(Duration::from_secs(2)).await;
    client.ping().await.unwrap();
}

#[tokio::test]
async fn unpair_ends_the_pairing_on_both_sides() {
    let wallet = start().await;
    let store = wallet.store();
    let client = pair(&wallet, store.clone()).await;
    grant(&client).await;
    assert_eq!(wallet.provider.paired_clients().len(), 1);

    client.unpair().await.unwrap();
    assert_eq!(store.load(PROVIDER_ID).unwrap(), None);
    assert!(wallet.provider.paired_clients().is_empty());
    assert_eq!(client.ping().await, Err(Error::ConnectionClosed));
    assert!(matches!(
        Client::connect_remote(PROVIDER_ID, store).await,
        Err(Error::NotPaired)
    ));
}
