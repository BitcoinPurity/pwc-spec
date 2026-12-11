//! `NativeProvider`, `NativeLocalServer` and `NativeRemoteServer`.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

use napi::bindgen_prelude::{within_runtime_if_available, ClassInstance, Uint8Array};
use napi_derive::napi;
use pwc_provider::backend::{BackendEvent, WalletBackend};
use pwc_provider::local::{self, EndpointError};
use pwc_provider::provider::{DelegatedPrincipal, PairedClient, Provider, StateError};
use pwc_provider::remote::{self, Remote, RemoteError};
use pwc_provider::types::{Hash256, Id, Timestamp};
use serde_json::Value;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::backend::JsBackend;
use crate::convert::*;
use crate::memory::NativeMemory;
use crate::prompts::{self, JsGrantConstraints, JsPeerInfo, JsRemotePeer};
use crate::records::TRANSACTION_STATUSES;
use crate::JsConfig;

#[napi(object, use_nullable = true)]
pub struct JsPairedClient {
    pub client_id: String,
    pub claimed_name: String,
    pub claimed_description: Option<String>,
    pub paired_at: Time,
    pub last_connected_at: Time,
    pub peer: JsPeerInfo,
    pub remote: Option<JsRemotePeer>,
    pub is_delegator: bool,
}

#[napi(object, use_nullable = true)]
pub struct JsGrant {
    pub grant_id: String,
    pub client_id: String,
    pub network: String,
    pub scopes: Vec<String>,
    pub wallet_ids: Vec<String>,
    pub account_ids: Vec<String>,
    pub created_at: Time,
    pub expires_at: Option<Time>,
    pub status: String,
    pub constraints: Option<JsGrantConstraints>,
}

#[napi(object, use_nullable = true)]
pub struct JsDelegatedPrincipal {
    pub client_id: String,
    pub origin: String,
    pub is_private: bool,
}

/// The fields an event type does not take may be absent.
#[napi(object)]
pub struct JsBackendEvent {
    #[napi(js_name = "type")]
    pub kind: String,
    pub wallet_id: Option<String>,
    pub account_id: Option<String>,
    pub txid: Option<String>,
    pub status: Option<String>,
}

pub fn paired_client(c: &PairedClient) -> JsPairedClient {
    JsPairedClient {
        client_id: c.client_id.to_string(),
        claimed_name: c.claimed_name.to_string(),
        claimed_description: c.claimed_description.as_ref().map(|d| d.to_string()),
        paired_at: Time(c.paired_at),
        last_connected_at: Time(c.last_connected_at),
        peer: prompts::peer(&c.peer),
        remote: prompts::remote_peer(c.remote.as_ref()),
        is_delegator: c.delegator,
    }
}

fn json_timestamp(v: &Value) -> Result<Option<Timestamp>> {
    match v {
        Value::Null => Ok(None),
        v => serde_json::from_value(v.clone()).map(Some).map_err(invalid),
    }
}

fn json_strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect())
        .unwrap_or_default()
}

/// A `Grant` JSON object of `Provider::grants`.
fn grant(g: &Value) -> Result<JsGrant> {
    let text = |k: &str| g[k].as_str().unwrap_or_default().to_string();
    let constraints = match g.get("constraints") {
        Some(c) => Some(prompts::constraints(
            &serde_json::from_value(c.clone()).map_err(invalid)?,
        )),
        None => None,
    };
    Ok(JsGrant {
        grant_id: text("grant_id"),
        client_id: text("client_id"),
        network: text("network"),
        scopes: json_strings(&g["scopes"]),
        wallet_ids: json_strings(&g["wallet_ids"]),
        account_ids: json_strings(&g["account_ids"]),
        created_at: Time(json_timestamp(&g["created_at"])?.ok_or_else(|| invalid("a grant without created_at"))?),
        expires_at: json_timestamp(&g["expires_at"])?.map(Time),
        status: text("status"),
        constraints,
    })
}

fn event(e: JsBackendEvent) -> Result<BackendEvent> {
    let id = |v: Option<String>, field: &str| -> Result<Id> {
        parse(v.ok_or_else(|| invalid(format!("{field} is missing")))?)
    };
    Ok(match e.kind.as_str() {
        "wallet.locked" => BackendEvent::WalletLocked {
            wallet_id: id(e.wallet_id, "walletId")?,
        },
        "wallet.unlocked" => BackendEvent::WalletUnlocked {
            wallet_id: id(e.wallet_id, "walletId")?,
        },
        "wallet.syncChanged" => BackendEvent::WalletSyncChanged {
            wallet_id: id(e.wallet_id, "walletId")?,
        },
        "account.balanceChanged" => BackendEvent::BalanceChanged {
            account_id: id(e.account_id, "accountId")?,
        },
        "account.transactionChanged" => BackendEvent::TransactionChanged {
            account_id: id(e.account_id, "accountId")?,
            txid: parse::<Hash256>(e.txid.ok_or_else(|| invalid("txid is missing"))?)?.0,
            status: static_str(
                &e.status.ok_or_else(|| invalid("status is missing"))?,
                &TRANSACTION_STATUSES,
            )?,
        },
        other => return Err(invalid(format!("unexpected event type {other:?}"))),
    })
}

#[napi]
pub struct NativeProvider {
    provider: RwLock<Option<Arc<Provider>>>,
}

impl NativeProvider {
    pub fn get(&self) -> Result<Arc<Provider>> {
        self.provider.read().unwrap().clone().ok_or_else(closed)
    }
}

#[napi]
impl NativeProvider {
    /// A Provider on `memory` if given, otherwise on the JavaScript backend of `backend`; restored from
    /// `snapshot` if given.
    #[napi(factory)]
    pub fn open(
        memory: Option<ClassInstance<NativeMemory>>,
        backend: Option<crate::backend::Dispatcher>,
        config: JsConfig,
        prompts: prompts::Dispatcher,
        snapshot: Option<Uint8Array>,
    ) -> Result<NativeProvider> {
        // The Provider starts tasks, as for the expiry of restored grants, on the runtime of napi.
        within_runtime_if_available(|| {
            let backend: Arc<dyn WalletBackend> = match (memory, backend) {
                (Some(m), _) => m.get()?,
                (None, Some(b)) => Arc::new(JsBackend::new(b)),
                (None, None) => return Err(invalid("a backend is required")),
            };
            let config = crate::config_from_js(config)?;
            let (provider, receiver) = match snapshot {
                None => Provider::new(backend, config),
                Some(s) => Provider::with_state(backend, config, &s).map_err(|e| {
                    let kind = match e {
                        StateError::Corrupt(_) => "CORRUPT",
                        StateError::UnsupportedVersion(_) => "UNSUPPORTED_VERSION",
                    };
                    kinded("state", kind, e, None)
                })?,
            };
            prompts::spawn(receiver, prompts);
            Ok(NativeProvider {
                provider: RwLock::new(Some(provider)),
            })
        })
    }

    #[napi]
    pub fn save_state(&self) -> Result<Uint8Array> {
        Ok(self.get()?.save_state().into())
    }

    #[napi]
    pub fn paired_clients(&self) -> Result<Vec<JsPairedClient>> {
        Ok(self.get()?.paired_clients().iter().map(paired_client).collect())
    }

    #[napi]
    pub fn grants(&self) -> Result<Vec<JsGrant>> {
        self.get()?.grants().iter().map(grant).collect()
    }

    #[napi]
    pub fn revoke_grant(&self, grant_id: String) -> Result<bool> {
        Ok(self.get()?.revoke_grant(&grant_id))
    }

    #[napi]
    pub fn unpair_client(&self, client_id: String) -> Result<()> {
        self.get()?.unpair_client(&client_id);
        Ok(())
    }

    #[napi]
    pub fn delegated_principals(&self, client_id: String) -> Result<Vec<JsDelegatedPrincipal>> {
        Ok(self
            .get()?
            .delegated_principals(&client_id)
            .iter()
            .map(|d: &DelegatedPrincipal| JsDelegatedPrincipal {
                client_id: d.client_id.to_string(),
                origin: d.origin.clone(),
                is_private: d.private,
            })
            .collect())
    }

    #[napi]
    pub fn revoke_delegated(&self, client_id: String) -> Result<bool> {
        Ok(self.get()?.revoke_delegated(&client_id))
    }

    #[napi]
    pub fn notify(&self, e: JsBackendEvent) -> Result<()> {
        let e = event(e)?;
        self.get()?.notify(e);
        Ok(())
    }

    /// Releases this handle. Servers and their open connections keep the Provider running until they end.
    #[napi]
    pub fn close(&self) {
        self.provider.write().unwrap().take();
    }
}

// ---------------------------------------------------------------------------------------------------------
// LOCAL server

fn endpoint_error(e: EndpointError) -> napi::Error {
    let (kind, path) = match &e {
        EndpointError::UnsafeDirectory(p) => ("UNSAFE_DIRECTORY", p),
        EndpointError::PathTooLong(p) => ("PATH_TOO_LONG", p),
        EndpointError::AlreadyRunning(p) => ("ALREADY_RUNNING", p),
        EndpointError::NameTaken(p) => ("NAME_TAKEN", p),
        EndpointError::Io(p, _) => ("IO", p),
    };
    kinded("endpoint", kind, &e, Some(path.to_string_lossy().into_owned()))
}

/// The endpoint in `dir`, or the platform's default endpoint when `dir` is `None`.
#[cfg(unix)]
fn bind(dir: Option<String>, provider_id: &str) -> Result<local::Endpoint> {
    let dir = match dir {
        Some(d) => PathBuf::from(d),
        None => local::default_directory().ok_or_else(|| {
            kinded(
                "endpoint",
                "IO",
                "cannot determine the endpoint directory: neither XDG_RUNTIME_DIR nor HOME is usable",
                Some(String::new()),
            )
        })?,
    };
    local::bind(&dir, provider_id).map_err(endpoint_error)
}

#[cfg(windows)]
fn bind(dir: Option<String>, provider_id: &str) -> Result<local::Endpoint> {
    if dir.is_some() {
        return Err(napi::Error::from_reason(
            "Windows endpoints are named pipes and have no directory",
        ));
    }
    local::bind_pipe(provider_id).map_err(endpoint_error)
}

#[napi]
pub struct NativeLocalServer {
    task: Mutex<Option<JoinHandle<()>>>,
    path: String,
}

#[napi]
impl NativeLocalServer {
    #[napi(factory)]
    pub fn start(provider: &NativeProvider, directory: Option<String>, provider_id: String) -> Result<Self> {
        let provider = provider.get()?;
        within_runtime_if_available(|| {
            let endpoint = bind(directory, &provider_id)?;
            let path = endpoint.path().to_string_lossy().into_owned();
            let task = tokio::spawn(local::serve(provider, endpoint));
            Ok(NativeLocalServer {
                task: Mutex::new(Some(task)),
                path,
            })
        })
    }

    #[napi]
    pub fn path(&self) -> String {
        self.path.clone()
    }

    /// Stops serving; resolves once the endpoint is dropped and its socket file removed.
    #[napi]
    pub async fn close(&self) {
        let task = self.task.lock().unwrap().take();
        if let Some(task) = task {
            task.abort();
            let _ = task.await;
        }
    }
}

// ---------------------------------------------------------------------------------------------------------
// REMOTE transport

fn remote_error(e: RemoteError) -> napi::Error {
    let kind = match &e {
        RemoteError::InvalidRelay(_) => "INVALID_RELAY",
        RemoteError::InvalidUri(_) => "INVALID_URI",
        RemoteError::Refused => "REFUSED",
        RemoteError::Expired => "EXPIRED",
        RemoteError::RelayUnavailable => "RELAY_UNAVAILABLE",
        RemoteError::DelegationDisabled => "DELEGATION_DISABLED",
    };
    kinded("remote", kind, e, None)
}

#[napi]
pub struct NativeRemoteServer {
    remote: Mutex<Option<Arc<Remote>>>,
    /// Dropped by `close`, which ends the pairings that wait for the User.
    closed: Mutex<Option<watch::Sender<()>>>,
}

#[napi]
impl NativeRemoteServer {
    #[napi(factory)]
    pub fn start(provider: &NativeProvider, provider_id: String, relays: Vec<String>) -> Result<Self> {
        let provider = provider.get()?;
        let remote =
            within_runtime_if_available(|| remote::start(provider, &provider_id, &relays)).map_err(remote_error)?;
        Ok(NativeRemoteServer {
            remote: Mutex::new(Some(Arc::new(remote))),
            closed: Mutex::new(Some(watch::channel(()).0)),
        })
    }

    /// Resolves once the pairing is made; rejects if it fails or the server is closed.
    #[napi]
    pub async fn pair(&self, uri: String) -> Result<JsPairedClient> {
        let remote = self.remote.lock().unwrap().clone().ok_or_else(closed)?;
        let mut ended = self.closed.lock().unwrap().as_ref().ok_or_else(closed)?.subscribe();
        tokio::select! {
            paired = remote.pair(&uri) => paired.map(|c| paired_client(&c)).map_err(remote_error),
            _ = ended.changed() => Err(closed()),
        }
    }

    /// Closes the relay connections. The pairings stay in the Provider's state for the next `start`.
    #[napi]
    pub fn close(&self) {
        self.remote.lock().unwrap().take();
        self.closed.lock().unwrap().take();
    }
}
