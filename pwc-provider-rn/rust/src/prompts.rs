//! The prompts of the Provider, which the TypeScript layer pulls one at a time, and the objects that answer them.

use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use pwc_provider::prompt::{Delegation, GrantChoice, Prompt, RemotePeer, Requester};
use pwc_provider::types::{GrantConstraints, PositiveSats};
use tokio::sync::oneshot;

use crate::convert::*;
use crate::error::{failed, Result};

#[derive(uniffi::Record)]
pub struct JsRemotePeer {
    pub client_key: String,
    pub relays: Vec<String>,
}

#[derive(uniffi::Record)]
pub struct JsDelegation {
    pub origin: String,
    pub is_private: bool,
    pub via_client_id: String,
    pub via_name: String,
}

#[derive(uniffi::Record)]
pub struct JsRequester {
    pub client_id: String,
    pub claimed_name: String,
    pub remote: Option<JsRemotePeer>,
    pub delegation: Option<JsDelegation>,
}

#[derive(uniffi::Record)]
pub struct JsGrantConstraints {
    pub max_amount_sats_per_request: Option<f64>,
    pub valid_until: Option<SystemTime>,
}

#[derive(uniffi::Record)]
pub struct JsRemotePairingRequest {
    pub claimed_name: String,
    pub relays: Vec<String>,
    pub sas: String,
    pub client_key: String,
    pub is_delegator: bool,
}

#[derive(uniffi::Record)]
pub struct JsPermissionRequest {
    pub requester: JsRequester,
    pub scopes: Vec<String>,
    pub network: Option<String>,
    pub wallet_ids: Vec<String>,
    pub account_ids: Vec<String>,
    pub expires_at: Option<SystemTime>,
    pub constraints: Option<JsGrantConstraints>,
}

#[derive(uniffi::Record)]
pub struct JsGrantChoice {
    pub network: String,
    pub scopes: Vec<String>,
    pub wallet_ids: Vec<String>,
    pub account_ids: Vec<String>,
    pub expires_at: Option<SystemTime>,
    pub constraints: Option<JsGrantConstraints>,
}

#[derive(uniffi::Record)]
pub struct JsOutputSummary {
    pub address: Option<String>,
    pub script_pub_key: String,
    pub amount_sats: f64,
    pub to_this_account: bool,
}

#[derive(uniffi::Record)]
pub struct JsPsbtSignRequest {
    pub requester: JsRequester,
    pub account_id: String,
    pub network: String,
    pub inputs_to_sign: Vec<f64>,
    pub input_count: f64,
    pub outputs: Vec<JsOutputSummary>,
    pub fee_sats: f64,
    pub fee_rate_sat_per_kvb: f64,
    pub psbt: Vec<u8>,
}

#[derive(uniffi::Record)]
pub struct JsMessageSignRequest {
    pub requester: JsRequester,
    pub account_id: String,
    pub network: String,
    pub address: String,
    pub message: String,
    pub format: String,
}

/// A prompt: its kind, the text of the Rust library, the request of its kind and the object that answers it.
#[derive(uniffi::Record)]
pub struct JsPrompt {
    pub kind: String,
    pub text: String,
    pub remote_pairing: Option<JsRemotePairingRequest>,
    pub permission: Option<JsPermissionRequest>,
    pub psbt_sign: Option<JsPsbtSignRequest>,
    pub message_sign: Option<JsMessageSignRequest>,
    pub reply: Arc<NativePrompt>,
}

enum Reply {
    Bool(oneshot::Sender<bool>),
    Grant(oneshot::Sender<Option<GrantChoice>>),
}

/// The answer to a prompt, taken out when the prompt is answered. Dropping it unanswered, as when the TypeScript
/// object is garbage-collected, refuses the prompt.
#[derive(uniffi::Object)]
pub struct NativePrompt {
    reply: Mutex<Option<Reply>>,
}

fn answered() -> crate::error::NativeError {
    failed("the prompt was already answered")
}

#[uniffi::export]
impl NativePrompt {
    /// Whether the Provider withdrew the prompt, which no longer waits for an answer.
    pub fn is_withdrawn(&self) -> bool {
        self.reply.lock().unwrap().as_ref().is_some_and(|r| match r {
            Reply::Bool(s) => s.is_closed(),
            Reply::Grant(s) => s.is_closed(),
        })
    }

    /// Approves or refuses; a permission prompt is only refused this way.
    pub fn answer(&self, approve: bool) -> Result<()> {
        match self.reply.lock().unwrap().take().ok_or_else(answered)? {
            Reply::Bool(s) => {
                let _ = s.send(approve);
            }
            Reply::Grant(s) => {
                let _ = s.send(None);
            }
        }
        Ok(())
    }

    /// Grants a permission prompt; an invalid choice leaves it unanswered.
    pub fn grant(&self, choice: JsGrantChoice) -> Result<()> {
        let choice = grant_choice(choice)?;
        match self.reply.lock().unwrap().take().ok_or_else(answered)? {
            Reply::Grant(s) => {
                let _ = s.send(Some(choice));
            }
            Reply::Bool(_) => unreachable!("only a permission prompt takes a grant choice"),
        }
        Ok(())
    }
}

pub fn remote_peer(p: &RemotePeer) -> JsRemotePeer {
    JsRemotePeer {
        client_key: p.client_key.clone(),
        relays: p.relays.clone(),
    }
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
        remote: r.remote.as_ref().map(remote_peer),
        delegation: r.delegation.as_ref().map(delegation),
    }
}

pub fn constraints(c: &GrantConstraints) -> JsGrantConstraints {
    JsGrantConstraints {
        max_amount_sats_per_request: c.max_amount_sats_per_request.map(|m| m.0 as f64),
        valid_until: c.valid_until.map(time),
    }
}

fn strings<T: ToString>(items: &[T]) -> Vec<String> {
    items.iter().map(|i| i.to_string()).collect()
}

/// The prompt as JavaScript receives it; none for a LOCAL pairing, which a REMOTE Provider never asks and which
/// is refused when it is dropped.
pub fn prompt(prompt: Prompt) -> Option<JsPrompt> {
    let text = prompt.to_string();
    let js = |kind: &str, reply: Reply| JsPrompt {
        kind: kind.into(),
        text: text.clone(),
        remote_pairing: None,
        permission: None,
        psbt_sign: None,
        message_sign: None,
        reply: Arc::new(NativePrompt {
            reply: Mutex::new(Some(reply)),
        }),
    };
    Some(match prompt {
        Prompt::Pairing { .. } => return None,
        Prompt::RemotePairing { request: r, reply } => JsPrompt {
            remote_pairing: Some(JsRemotePairingRequest {
                claimed_name: r.claimed_name.to_string(),
                relays: r.relays,
                sas: r.sas,
                client_key: r.client_key,
                is_delegator: r.delegator,
            }),
            ..js("remotePairing", Reply::Bool(reply))
        },
        Prompt::Permissions { request: r, reply } => JsPrompt {
            permission: Some(JsPermissionRequest {
                requester: requester(&r.requester),
                scopes: strings(&r.scopes),
                network: r.network.as_ref().map(|n| n.to_string()),
                wallet_ids: strings(&r.wallet_ids),
                account_ids: strings(&r.account_ids),
                expires_at: r.expires_at.map(time),
                constraints: r.constraints.as_ref().map(constraints),
            }),
            ..js("permission", Reply::Grant(reply))
        },
        Prompt::SignPsbt { request: r, reply } => JsPrompt {
            psbt_sign: Some(JsPsbtSignRequest {
                requester: requester(&r.requester),
                account_id: r.account_id.to_string(),
                network: r.network,
                inputs_to_sign: r.inputs_to_sign.iter().map(|i| f64::from(*i)).collect(),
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
                psbt: r.psbt,
            }),
            ..js("psbtSign", Reply::Bool(reply))
        },
        Prompt::SignMessage { request: r, reply } => JsPrompt {
            message_sign: Some(JsMessageSignRequest {
                requester: requester(&r.requester),
                account_id: r.account_id.to_string(),
                network: r.network,
                address: r.address,
                message: r.message,
                format: name(&r.format),
            }),
            ..js("messageSign", Reply::Bool(reply))
        },
    })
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
                valid_until: k.valid_until.map(from_time).transpose()?,
            })
        })
        .transpose()?;
    Ok(GrantChoice {
        network: parse(c.network)?,
        scopes: parse_all(c.scopes)?,
        wallet_ids: parse_all(c.wallet_ids)?,
        account_ids: parse_all(c.account_ids)?,
        expires_at: c.expires_at.map(from_time).transpose()?,
        constraints,
    })
}
