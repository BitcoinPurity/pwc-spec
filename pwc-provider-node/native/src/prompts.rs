//! The prompt task, which hands each `Prompt` to the JavaScript dispatcher, and the reply objects.

use std::sync::Mutex;

use napi::bindgen_prelude::{FnArgs, Uint8Array};
use napi::threadsafe_function::{ThreadsafeFunction, ThreadsafeFunctionCallMode};
use napi::Status;
use napi_derive::napi;
use pwc_provider::prompt::{Delegation, GrantChoice, PeerInfo, Prompt, RemotePeer, Requester};
use pwc_provider::provider::PromptReceiver;
use pwc_provider::types::{GrantConstraints, PositiveSats};
use tokio::sync::oneshot;

use crate::convert::*;

#[napi(object, use_nullable = true)]
pub struct JsPeerInfo {
    pub pid: Option<i32>,
    pub executable: Option<String>,
}

#[napi(object, use_nullable = true)]
pub struct JsRemotePeer {
    pub client_key: String,
    pub relays: Vec<String>,
}

#[napi(object, use_nullable = true)]
pub struct JsDelegation {
    pub origin: String,
    pub is_private: bool,
    pub via_client_id: String,
    pub via_name: String,
}

#[napi(object, use_nullable = true)]
pub struct JsRequester {
    pub client_id: String,
    pub claimed_name: String,
    pub peer: JsPeerInfo,
    pub remote: Option<JsRemotePeer>,
    pub delegation: Option<JsDelegation>,
}

#[napi(object, use_nullable = true)]
pub struct JsGrantConstraints {
    pub max_amount_sats_per_request: Option<f64>,
    pub valid_until: Option<Time>,
}

#[napi(object, use_nullable = true)]
pub struct JsPairingRequest {
    pub claimed_name: String,
    pub claimed_description: Option<String>,
    pub pairing_code: String,
    pub peer: JsPeerInfo,
}

#[napi(object, use_nullable = true)]
pub struct JsRemotePairingRequest {
    pub claimed_name: String,
    pub relays: Vec<String>,
    pub sas: String,
    pub client_key: String,
}

#[napi(object, use_nullable = true)]
pub struct JsPermissionRequest {
    pub requester: JsRequester,
    pub scopes: Vec<String>,
    pub network: Option<String>,
    pub wallet_ids: Vec<String>,
    pub account_ids: Vec<String>,
    pub expires_at: Option<Time>,
    pub constraints: Option<JsGrantConstraints>,
}

#[napi(object, use_nullable = true)]
pub struct JsGrantChoice {
    pub network: String,
    pub scopes: Vec<String>,
    pub wallet_ids: Vec<String>,
    pub account_ids: Vec<String>,
    pub expires_at: Option<Time>,
    pub constraints: Option<JsGrantConstraints>,
}

#[napi(object, use_nullable = true)]
pub struct JsOutputSummary {
    pub address: Option<String>,
    pub script_pub_key: String,
    pub amount_sats: f64,
    pub to_this_account: bool,
}

#[napi(object, use_nullable = true)]
pub struct JsPsbtSignRequest {
    pub requester: JsRequester,
    pub account_id: String,
    pub network: String,
    pub inputs_to_sign: Vec<u32>,
    pub input_count: f64,
    pub outputs: Vec<JsOutputSummary>,
    pub fee_sats: f64,
    pub fee_rate_sat_per_kvb: f64,
    pub psbt: Uint8Array,
}

#[napi(object, use_nullable = true)]
pub struct JsMessageSignRequest {
    pub requester: JsRequester,
    pub account_id: String,
    pub network: String,
    pub address: String,
    pub message: String,
    pub format: String,
}

/// A prompt: its kind, the text of the Rust library, and the request of its kind.
#[napi(object, use_nullable = true)]
pub struct JsPrompt {
    pub kind: String,
    pub text: String,
    pub pairing: Option<JsPairingRequest>,
    pub remote_pairing: Option<JsRemotePairingRequest>,
    /// For a REMOTE pairing: the Client asks to act on behalf of websites.
    pub delegator: bool,
    pub permissions: Option<JsPermissionRequest>,
    pub sign_psbt: Option<JsPsbtSignRequest>,
    pub sign_message: Option<JsMessageSignRequest>,
}

enum Reply {
    Bool(oneshot::Sender<bool>),
    Grant(oneshot::Sender<Option<GrantChoice>>),
}

impl Reply {
    fn is_closed(&self) -> bool {
        match self {
            Reply::Bool(s) => s.is_closed(),
            Reply::Grant(s) => s.is_closed(),
        }
    }
}

/// The answer to a prompt, taken out when the prompt is answered; dropping it unanswered refuses the prompt.
#[napi]
pub struct PromptReply {
    reply: Mutex<Option<Reply>>,
}

#[napi]
impl PromptReply {
    /// Whether the Provider withdrew the prompt.
    #[napi]
    pub fn is_withdrawn(&self) -> bool {
        self.reply.lock().unwrap().as_ref().is_some_and(Reply::is_closed)
    }

    /// Approves or refuses; false if the prompt was already answered.
    #[napi]
    pub fn answer(&self, approve: bool) -> bool {
        match self.reply.lock().unwrap().take() {
            Some(Reply::Bool(s)) => {
                let _ = s.send(approve);
                true
            }
            Some(Reply::Grant(s)) => {
                let _ = s.send(None);
                true
            }
            None => false,
        }
    }

    /// Grants a permission prompt; false if the prompt was already answered.
    #[napi]
    pub fn grant(&self, choice: JsGrantChoice) -> Result<bool> {
        let choice = grant_choice(choice)?;
        let mut reply = self.reply.lock().unwrap();
        match reply.take() {
            Some(Reply::Grant(s)) => {
                let _ = s.send(Some(choice));
                Ok(true)
            }
            Some(other) => {
                *reply = Some(other);
                Err(invalid("only a permission prompt takes a grant choice"))
            }
            None => Ok(false),
        }
    }
}

pub type Dispatcher =
    ThreadsafeFunction<FnArgs<(JsPrompt, PromptReply)>, (), FnArgs<(JsPrompt, PromptReply)>, Status, false, true>;

/// Delivers each prompt to the dispatcher, in order, until the Provider is gone.
pub fn spawn(mut prompts: PromptReceiver, dispatcher: Dispatcher) {
    tokio::spawn(async move {
        while let Some(prompt) = prompts.recv().await {
            let (prompt, reply) = prompt_to_js(prompt);
            let reply = PromptReply {
                reply: Mutex::new(Some(reply)),
            };
            dispatcher.call(FnArgs::from((prompt, reply)), ThreadsafeFunctionCallMode::NonBlocking);
        }
    });
}

pub fn peer(p: &PeerInfo) -> JsPeerInfo {
    JsPeerInfo {
        pid: p.pid,
        executable: p.executable.as_ref().map(|e| e.to_string_lossy().into_owned()),
    }
}

/// The Client of a REMOTE pairing, or none for a LOCAL one.
pub fn remote_peer(p: Option<&RemotePeer>) -> Option<JsRemotePeer> {
    p.map(|p| JsRemotePeer {
        client_key: p.client_key.clone(),
        relays: p.relays.clone(),
    })
}

fn delegation(d: &Delegation) -> JsDelegation {
    JsDelegation {
        origin: d.origin.clone(),
        is_private: d.private,
        via_client_id: d.via_client_id.to_string(),
        via_name: d.via_name.to_string(),
    }
}

fn requester(r: &Requester) -> JsRequester {
    JsRequester {
        client_id: r.client_id.to_string(),
        claimed_name: r.claimed_name.to_string(),
        peer: peer(&r.peer),
        remote: remote_peer(r.remote.as_ref()),
        delegation: r.delegation.as_ref().map(delegation),
    }
}

pub fn constraints(c: &GrantConstraints) -> JsGrantConstraints {
    JsGrantConstraints {
        max_amount_sats_per_request: c.max_amount_sats_per_request.map(|m| m.0 as f64),
        valid_until: c.valid_until.map(Time),
    }
}

fn strings<T: ToString>(items: &[T]) -> Vec<String> {
    items.iter().map(|i| i.to_string()).collect()
}

fn prompt_to_js(prompt: Prompt) -> (JsPrompt, Reply) {
    let text = prompt.to_string();
    let empty = |kind: &str| JsPrompt {
        kind: kind.into(),
        text: text.clone(),
        pairing: None,
        remote_pairing: None,
        delegator: false,
        permissions: None,
        sign_psbt: None,
        sign_message: None,
    };
    match prompt {
        Prompt::Pairing { request: r, reply } => (
            JsPrompt {
                pairing: Some(JsPairingRequest {
                    claimed_name: r.claimed_name.to_string(),
                    claimed_description: r.claimed_description.as_ref().map(|d| d.to_string()),
                    pairing_code: r.pairing_code,
                    peer: peer(&r.peer),
                }),
                ..empty("pairing")
            },
            Reply::Bool(reply),
        ),
        Prompt::RemotePairing { request: r, reply } => (
            JsPrompt {
                remote_pairing: Some(JsRemotePairingRequest {
                    claimed_name: r.claimed_name.to_string(),
                    relays: r.relays,
                    sas: r.sas,
                    client_key: r.client_key,
                }),
                delegator: r.delegator,
                ..empty("remotePairing")
            },
            Reply::Bool(reply),
        ),
        Prompt::Permissions { request: r, reply } => (
            JsPrompt {
                permissions: Some(JsPermissionRequest {
                    requester: requester(&r.requester),
                    scopes: strings(&r.scopes),
                    network: r.network.as_ref().map(|n| n.to_string()),
                    wallet_ids: strings(&r.wallet_ids),
                    account_ids: strings(&r.account_ids),
                    expires_at: r.expires_at.map(Time),
                    constraints: r.constraints.as_ref().map(constraints),
                }),
                ..empty("permissions")
            },
            Reply::Grant(reply),
        ),
        Prompt::SignPsbt { request: r, reply } => (
            JsPrompt {
                sign_psbt: Some(JsPsbtSignRequest {
                    requester: requester(&r.requester),
                    account_id: r.account_id.to_string(),
                    network: r.network,
                    inputs_to_sign: r.inputs_to_sign,
                    input_count: r.input_count as f64,
                    outputs: r
                        .outputs
                        .into_iter()
                        .map(|o| JsOutputSummary {
                            address: o.address,
                            script_pub_key: o.script_pub_key,
                            amount_sats: o.amount_sats as f64,
                            to_this_account: o.to_this_account,
                        })
                        .collect(),
                    fee_sats: r.fee_sats as f64,
                    fee_rate_sat_per_kvb: r.fee_rate_sat_per_kvb as f64,
                    psbt: r.psbt.into(),
                }),
                ..empty("signPsbt")
            },
            Reply::Bool(reply),
        ),
        Prompt::SignMessage { request: r, reply } => (
            JsPrompt {
                sign_message: Some(JsMessageSignRequest {
                    requester: requester(&r.requester),
                    account_id: r.account_id.to_string(),
                    network: r.network,
                    address: r.address,
                    message: r.message,
                    format: name(&r.format),
                }),
                ..empty("signMessage")
            },
            Reply::Bool(reply),
        ),
    }
}

fn grant_choice(c: JsGrantChoice) -> Result<GrantChoice> {
    let constraints = c
        .constraints
        .map(|k| -> Result<GrantConstraints> {
            Ok(GrantConstraints {
                max_amount_sats_per_request: k
                    .max_amount_sats_per_request
                    .map(|m| parse::<PositiveSats>(uint(m, "maxAmountSatsPerRequest")?.to_string()))
                    .transpose()?,
                valid_until: k.valid_until.map(|t| t.0),
            })
        })
        .transpose()?;
    Ok(GrantChoice {
        network: parse(c.network)?,
        scopes: parse_all(c.scopes)?,
        wallet_ids: parse_all(c.wallet_ids)?,
        account_ids: parse_all(c.account_ids)?,
        expires_at: c.expires_at.map(|t| t.0),
        constraints,
    })
}
