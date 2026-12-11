//! `NativeProvider`, its configuration, and the records of its host methods.

use std::sync::{Arc, RwLock};
use std::time::SystemTime;

use pwc_provider::backend::{BackendEvent, WalletBackend};
use pwc_provider::provider::{Config, PairedClient, PromptReceiver, Provider, RateLimit, StateError};
use pwc_provider::types::{Hash256, Id, Timestamp};
use serde_json::Value;
use tokio::sync::{watch, Mutex};

use crate::backend::{ForeignBackend, HostBackend};
use crate::convert::*;
use crate::error::{closed, invalid, NativeError, Result};
use crate::memory::NativeMemory;
use crate::prompts::{self, JsGrantConstraints, JsPrompt, JsRemotePeer};
use crate::records::TRANSACTION_STATUSES;
use crate::runtime;

#[derive(uniffi::Record)]
pub struct JsRateLimit {
    pub max: f64,
    pub window_ms: f64,
}

#[derive(uniffi::Record)]
pub struct JsLimits {
    pub max_page_size: f64,
    pub max_psbt_bytes: f64,
    pub max_combine_psbts: f64,
    pub max_raw_transaction_bytes: f64,
    pub max_message_bytes: f64,
    pub max_concurrent_operations: f64,
    pub operation_retention_seconds: f64,
    pub high_fee_rate: f64,
}

/// The items of the Rust `Config` that act on a REMOTE Provider.
#[derive(uniffi::Record)]
pub struct JsConfig {
    pub provider_name: String,
    pub provider_version: String,
    pub limits: JsLimits,
    pub pairing_timeout_ms: f64,
    pub approval_timeout_ms: f64,
    pub reservation_ttl_ms: f64,
    pub prompt_limit: JsRateLimit,
    pub event_buffer: f64,
    pub delegation: bool,
}

#[derive(uniffi::Record)]
pub struct JsLimitOptions {
    pub max_page_size: Option<f64>,
    pub max_psbt_bytes: Option<f64>,
    pub max_combine_psbts: Option<f64>,
    pub max_raw_transaction_bytes: Option<f64>,
    pub max_message_bytes: Option<f64>,
    pub max_concurrent_operations: Option<f64>,
    pub operation_retention_seconds: Option<f64>,
    pub high_fee_rate: Option<f64>,
}

/// `JsConfig` with every item optional; an absent item keeps the Rust default.
#[derive(uniffi::Record)]
pub struct JsConfigOptions {
    pub provider_name: Option<String>,
    pub provider_version: Option<String>,
    pub limits: Option<JsLimitOptions>,
    pub pairing_timeout_ms: Option<f64>,
    pub approval_timeout_ms: Option<f64>,
    pub reservation_ttl_ms: Option<f64>,
    pub prompt_limit: Option<JsRateLimit>,
    pub event_buffer: Option<f64>,
    pub delegation: Option<bool>,
}

#[derive(uniffi::Record)]
pub struct JsPairedClient {
    pub client_id: String,
    pub claimed_name: String,
    pub claimed_description: Option<String>,
    pub paired_at: SystemTime,
    pub last_connected_at: SystemTime,
    pub remote: Option<JsRemotePeer>,
    pub is_delegator: bool,
}

#[derive(uniffi::Record)]
pub struct JsGrant {
    pub grant_id: String,
    pub client_id: String,
    pub network: String,
    pub scopes: Vec<String>,
    pub wallet_ids: Vec<String>,
    pub account_ids: Vec<String>,
    pub created_at: SystemTime,
    pub expires_at: Option<SystemTime>,
    pub status: String,
    pub constraints: Option<JsGrantConstraints>,
}

#[derive(uniffi::Record)]
pub struct JsDelegatedPrincipal {
    pub client_id: String,
    pub origin: String,
    pub is_private: bool,
}

/// An event; the fields its kind does not take are absent.
#[derive(uniffi::Record)]
pub struct JsBackendEvent {
    pub kind: String,
    pub wallet_id: Option<String>,
    pub account_id: Option<String>,
    pub txid: Option<String>,
    pub status: Option<String>,
}

fn config(c: &Config) -> JsConfig {
    let l = &c.limits;
    JsConfig {
        provider_name: c.provider_name.clone(),
        provider_version: c.provider_version.clone(),
        limits: JsLimits {
            max_page_size: l.max_page_size as f64,
            max_psbt_bytes: l.max_psbt_bytes as f64,
            max_combine_psbts: l.max_combine_psbts as f64,
            max_raw_transaction_bytes: l.max_raw_transaction_bytes as f64,
            max_message_bytes: l.max_message_bytes as f64,
            max_concurrent_operations: l.max_concurrent_operations as f64,
            operation_retention_seconds: l.operation_retention_seconds as f64,
            high_fee_rate: l.high_fee_rate.0 as f64,
        },
        pairing_timeout_ms: ms(c.pairing_timeout),
        approval_timeout_ms: ms(c.approval_timeout),
        reservation_ttl_ms: ms(c.reservation_ttl),
        prompt_limit: JsRateLimit {
            max: c.prompt_limit.max as f64,
            window_ms: ms(c.prompt_limit.window),
        },
        event_buffer: c.event_buffer as f64,
        delegation: c.delegation,
    }
}

/// The Rust defaults with the items of `o`.
fn config_from(o: JsConfigOptions) -> Result<Config> {
    let mut c = Config::default();
    if let Some(v) = o.provider_name {
        c.provider_name = v;
    }
    if let Some(v) = o.provider_version {
        c.provider_version = v;
    }
    if let Some(l) = o.limits {
        let limits = &mut c.limits;
        for (value, item, what) in [
            (l.max_page_size, &mut limits.max_page_size, "maxPageSize"),
            (l.max_psbt_bytes, &mut limits.max_psbt_bytes, "maxPsbtBytes"),
            (l.max_combine_psbts, &mut limits.max_combine_psbts, "maxCombinePsbts"),
            (
                l.max_raw_transaction_bytes,
                &mut limits.max_raw_transaction_bytes,
                "maxRawTransactionBytes",
            ),
            (l.max_message_bytes, &mut limits.max_message_bytes, "maxMessageBytes"),
            (
                l.max_concurrent_operations,
                &mut limits.max_concurrent_operations,
                "maxConcurrentOperations",
            ),
            (
                l.operation_retention_seconds,
                &mut limits.operation_retention_seconds,
                "operationRetentionSeconds",
            ),
            (l.high_fee_rate, &mut limits.high_fee_rate.0, "highFeeRate"),
        ] {
            if let Some(v) = value {
                *item = uint(v, what)?;
            }
        }
    }
    for (value, item, what) in [
        (o.pairing_timeout_ms, &mut c.pairing_timeout, "pairingTimeoutMs"),
        (o.approval_timeout_ms, &mut c.approval_timeout, "approvalTimeoutMs"),
        (o.reservation_ttl_ms, &mut c.reservation_ttl, "reservationTtlMs"),
    ] {
        if let Some(v) = value {
            *item = millis(v, what)?;
        }
    }
    if let Some(r) = o.prompt_limit {
        c.prompt_limit = RateLimit {
            max: uint(r.max, "promptLimit.max")? as usize,
            window: millis(r.window_ms, "promptLimit.windowMs")?,
        };
    }
    if let Some(v) = o.event_buffer {
        c.event_buffer = match uint(v, "eventBuffer")? {
            0 => return Err(invalid("eventBuffer must be positive")),
            n => n as usize,
        };
    }
    if let Some(v) = o.delegation {
        c.delegation = v;
    }
    Ok(c)
}

#[uniffi::export]
pub fn default_config() -> JsConfig {
    config(&Config::default())
}

pub fn paired_client(c: &PairedClient) -> JsPairedClient {
    JsPairedClient {
        client_id: c.client_id.to_string(),
        claimed_name: c.claimed_name.to_string(),
        claimed_description: c.claimed_description.as_ref().map(|d| d.to_string()),
        paired_at: time(c.paired_at),
        last_connected_at: time(c.last_connected_at),
        remote: c.remote.as_ref().map(prompts::remote_peer),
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
        created_at: time(json_timestamp(&g["created_at"])?.ok_or_else(|| invalid("a grant without created_at"))?),
        expires_at: json_timestamp(&g["expires_at"])?.map(time),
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

fn state_error(e: StateError) -> NativeError {
    let kind = match e {
        StateError::Corrupt(_) => "CORRUPT",
        StateError::UnsupportedVersion(_) => "UNSUPPORTED_VERSION",
    };
    NativeError::State {
        kind: kind.into(),
        message: e.to_string(),
    }
}

#[derive(uniffi::Object)]
pub struct NativeProvider {
    provider: RwLock<Option<Arc<Provider>>>,
    /// Dropped at `close`, which refuses the prompts it holds and those that come later.
    prompts: Mutex<Option<PromptReceiver>>,
    closing: watch::Sender<bool>,
}

impl NativeProvider {
    pub fn get(&self) -> Result<Arc<Provider>> {
        self.provider.read().unwrap().clone().ok_or_else(closed)
    }

    fn open(backend: Arc<dyn WalletBackend>, config: JsConfigOptions, state: Option<String>) -> Result<Arc<Self>> {
        let config = config_from(config)?;
        // The Provider schedules the expiry of restored grants on the runtime.
        let _runtime = runtime().enter();
        let (provider, prompts) = match state {
            None => Provider::new(backend, config),
            Some(s) => Provider::with_state(backend, config, s.as_bytes()).map_err(state_error)?,
        };
        Ok(Arc::new(NativeProvider {
            provider: RwLock::new(Some(provider)),
            prompts: Mutex::new(Some(prompts)),
            closing: watch::channel(false).0,
        }))
    }
}

#[uniffi::export]
impl NativeProvider {
    /// A Provider on the in-memory backend, which it calls without JavaScript; restored from `state` if given.
    #[uniffi::constructor]
    pub fn with_memory(memory: Arc<NativeMemory>, config: JsConfigOptions, state: Option<String>) -> Result<Arc<Self>> {
        Self::open(memory.get()?, config, state)
    }

    /// A Provider on a TypeScript backend; restored from `state` if given.
    #[uniffi::constructor]
    pub fn with_backend(
        backend: Arc<dyn ForeignBackend>,
        config: JsConfigOptions,
        state: Option<String>,
    ) -> Result<Arc<Self>> {
        Self::open(Arc::new(HostBackend::new(backend)), config, state)
    }

    /// The next prompt; none once the Provider is closed.
    pub async fn next_prompt(&self) -> Option<JsPrompt> {
        let mut closing = self.closing.subscribe();
        let mut prompts = self.prompts.lock().await;
        loop {
            let receiver = prompts.as_mut()?;
            let next = tokio::select! {
                p = receiver.recv() => p,
                _ = closing.wait_for(|c| *c) => None,
            };
            match next {
                Some(p) => {
                    if let Some(p) = prompts::prompt(p) {
                        return Some(p);
                    }
                }
                None => {
                    prompts.take();
                    return None;
                }
            }
        }
    }

    pub fn config(&self) -> Result<JsConfig> {
        Ok(config(self.get()?.config()))
    }

    pub fn save_state(&self) -> Result<String> {
        Ok(String::from_utf8(self.get()?.save_state()).expect("the state is JSON text"))
    }

    pub fn paired_clients(&self) -> Result<Vec<JsPairedClient>> {
        Ok(self.get()?.paired_clients().iter().map(paired_client).collect())
    }

    pub fn grants(&self) -> Result<Vec<JsGrant>> {
        self.get()?.grants().iter().map(grant).collect()
    }

    pub fn revoke_grant(&self, grant_id: String) -> Result<bool> {
        Ok(self.get()?.revoke_grant(&grant_id))
    }

    pub fn unpair_client(&self, client_id: String) -> Result<()> {
        self.get()?.unpair_client(&client_id);
        Ok(())
    }

    pub fn delegated_principals(&self, client_id: String) -> Result<Vec<JsDelegatedPrincipal>> {
        Ok(self
            .get()?
            .delegated_principals(&client_id)
            .into_iter()
            .map(|d| JsDelegatedPrincipal {
                client_id: d.client_id.to_string(),
                origin: d.origin,
                is_private: d.private,
            })
            .collect())
    }

    pub fn revoke_delegated(&self, client_id: String) -> Result<bool> {
        Ok(self.get()?.revoke_delegated(&client_id))
    }

    pub fn notify(&self, e: JsBackendEvent) -> Result<()> {
        let event = event(e)?;
        self.get()?.notify(event);
        Ok(())
    }

    /// Releases this handle and ends the delivery of prompts. A REMOTE server keeps the Provider running.
    pub fn close(&self) {
        self.provider.write().unwrap().take();
        self.closing.send_replace(true);
        // While `next_prompt` waits it holds the receiver, and drops it itself.
        if let Ok(mut prompts) = self.prompts.try_lock() {
            prompts.take();
        }
    }
}
