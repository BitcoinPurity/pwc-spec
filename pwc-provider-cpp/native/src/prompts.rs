//! The prompt thread, which hands each `Prompt` to the host's handler, and the answer handles.

#![allow(non_camel_case_types)]

use std::sync::Mutex;

use pwc_provider::prompt::{GrantChoice, Prompt};
use pwc_provider::provider::PromptReceiver;
use tokio::sync::oneshot;

use crate::convert::*;
use crate::ffi::*;
use crate::records::*;
use crate::{call, call_void, Error, Result};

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

/// Taken out when the prompt is answered; dropping it unanswered refuses the prompt.
pub struct pwc_prompt(Mutex<Option<Reply>>);

struct Handler(pwc_prompt_handler);

// SAFETY: the host promises that its handler may be called from a thread of the library.
unsafe impl Send for Handler {}

impl Handler {
    fn get(self) -> pwc_prompt_handler {
        self.0
    }
}

/// Hands each prompt to `handler.on_prompt`, in order, until the Provider is gone; then calls `handler.release`.
pub fn spawn(mut prompts: PromptReceiver, handler: pwc_prompt_handler) {
    let handler = Handler(handler);
    std::thread::Builder::new()
        .name("pwc-prompts".into())
        .spawn(move || {
            let h = handler.get();
            let on_prompt = h.on_prompt.expect("checked by pwc_provider_create");
            while let Some(prompt) = prompts.blocking_recv() {
                let mut arena = Arena::default();
                let (info, reply) = info(&mut arena, prompt);
                let handle = Box::into_raw(Box::new(pwc_prompt(Mutex::new(Some(reply)))));
                // SAFETY: the host's callback, which owns `handle` from now on.
                unsafe { on_prompt(h.ctx, handle, &info) };
            }
            if let Some(release) = h.release {
                // SAFETY: the host's release callback, called once.
                unsafe { release(h.ctx) };
            }
        })
        .expect("start the prompt thread");
}

fn info(a: &mut Arena, prompt: Prompt) -> (pwc_prompt_info, Reply) {
    let mut info = pwc_prompt_info {
        kind: 0,
        text: a.str(&prompt.to_string()),
        pairing: std::ptr::null(),
        remote_pairing: std::ptr::null(),
        permission: std::ptr::null(),
        sign_psbt: std::ptr::null(),
        sign_message: std::ptr::null(),
    };
    let reply = match prompt {
        Prompt::Pairing { request: r, reply } => {
            let v = pwc_pairing_request {
                claimed_name: a.str(r.claimed_name.as_str()),
                claimed_description: a.opt_str(r.claimed_description.as_ref().map(|d| d.as_str())),
                pairing_code: a.str(&r.pairing_code),
                peer: peer_info(a, &r.peer),
            };
            info.kind = PWC_PROMPT_PAIRING;
            info.pairing = a.keep(v);
            Reply::Bool(reply)
        }
        Prompt::RemotePairing { request: r, reply } => {
            let v = pwc_remote_pairing_request {
                claimed_name: a.str(r.claimed_name.as_str()),
                relays: a.strs(&r.relays),
                sas: a.str(&r.sas),
                client_key: a.str(&r.client_key),
                delegator: r.delegator,
            };
            info.kind = PWC_PROMPT_REMOTE_PAIRING;
            info.remote_pairing = a.keep(v);
            Reply::Bool(reply)
        }
        Prompt::Permissions { request: r, reply } => {
            let v = pwc_permission_request {
                requester: requester(a, &r.requester),
                scopes: a.strs(&r.scopes.iter().map(|s| s.as_str()).collect::<Vec<_>>()),
                network: a.opt_str(r.network.as_ref().map(|n| n.as_str())),
                wallet_ids: a.strs(&r.wallet_ids.iter().map(|s| s.as_str()).collect::<Vec<_>>()),
                account_ids: a.strs(&r.account_ids.iter().map(|s| s.as_str()).collect::<Vec<_>>()),
                has_expires_at: r.expires_at.is_some(),
                expires_at_ms: r.expires_at.map_or(0, millis),
                constraints: constraints(a, r.constraints.as_ref()),
            };
            info.kind = PWC_PROMPT_PERMISSION;
            info.permission = a.keep(v);
            Reply::Grant(reply)
        }
        Prompt::SignPsbt { request: r, reply } => {
            let outputs: Vec<pwc_output_summary> = r
                .outputs
                .iter()
                .map(|o| pwc_output_summary {
                    address: a.opt_str(o.address.as_deref()),
                    script_pub_key: a.str(&o.script_pub_key),
                    amount_sats: o.amount_sats,
                    to_this_account: o.to_this_account,
                })
                .collect();
            let (outputs, outputs_len) = a.vec(outputs);
            let v = pwc_psbt_sign_request {
                requester: requester(a, &r.requester),
                account_id: a.str(r.account_id.as_str()),
                network: a.str(&r.network),
                inputs_to_sign: a.u32s(r.inputs_to_sign.clone()),
                input_count: r.input_count as u64,
                outputs,
                outputs_len,
                fee_sats: r.fee_sats,
                fee_rate_sat_per_kvb: r.fee_rate_sat_per_kvb,
                psbt: a.bytes(r.psbt.clone()),
            };
            info.kind = PWC_PROMPT_SIGN_PSBT;
            info.sign_psbt = a.keep(v);
            Reply::Bool(reply)
        }
        Prompt::SignMessage { request: r, reply } => {
            let message = a.bytes(r.message.clone().into_bytes());
            let v = pwc_message_sign_request {
                requester: requester(a, &r.requester),
                account_id: a.str(r.account_id.as_str()),
                network: a.str(&r.network),
                address: a.str(&r.address),
                message: pwc_str {
                    data: message.data.cast(),
                    len: message.len,
                },
                format: enum_value(&r.format, &MESSAGE_FORMATS),
            };
            info.kind = PWC_PROMPT_SIGN_MESSAGE;
            info.sign_message = a.keep(v);
            Reply::Bool(reply)
        }
    };
    (info, reply)
}

#[no_mangle]
pub unsafe extern "C" fn pwc_prompt_is_withdrawn(prompt: *const pwc_prompt) -> bool {
    let mut withdrawn = false;
    call_void(|| {
        if let Some(p) = prompt.as_ref() {
            withdrawn = p.0.lock().unwrap().as_ref().is_some_and(Reply::is_closed);
        }
    });
    withdrawn
}

#[no_mangle]
pub unsafe extern "C" fn pwc_prompt_answer(prompt: *mut pwc_prompt, approve: bool) -> pwc_status {
    call(|| {
        let mut reply = ref_arg(prompt, "prompt")?.0.lock().unwrap();
        match reply.take() {
            Some(Reply::Bool(s)) => {
                let _ = s.send(approve);
                Ok(())
            }
            Some(Reply::Grant(s)) if !approve => {
                let _ = s.send(None);
                Ok(())
            }
            Some(grant) => {
                *reply = Some(grant);
                Err(invalid("a permission prompt is approved with pwc_prompt_grant"))
            }
            None => Err(Error::AlreadyAnswered),
        }
    })
}

unsafe fn grant_choice(c: &pwc_grant_choice) -> Result<GrantChoice> {
    Ok(GrantChoice {
        network: parse(str_arg(c.network, "network")?)?,
        scopes: parse_all(&strings_arg(c.scopes, "scopes")?)?,
        wallet_ids: parse_all(&strings_arg(c.wallet_ids, "wallet_ids")?)?,
        account_ids: parse_all(&strings_arg(c.account_ids, "account_ids")?)?,
        expires_at: opt_timestamp(c.has_expires_at, c.expires_at_ms)?,
        constraints: from_constraints(c.constraints)?,
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_prompt_grant(prompt: *mut pwc_prompt, choice: *const pwc_grant_choice) -> pwc_status {
    call(|| {
        let prompt = ref_arg(prompt, "prompt")?;
        let choice = grant_choice(ref_arg(choice, "choice")?)?;
        let mut reply = prompt.0.lock().unwrap();
        match reply.take() {
            Some(Reply::Grant(s)) => {
                let _ = s.send(Some(choice));
                Ok(())
            }
            Some(other) => {
                *reply = Some(other);
                Err(invalid("only a permission prompt takes a grant choice"))
            }
            None => Err(Error::AlreadyAnswered),
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_prompt_free(prompt: *mut pwc_prompt) {
    if !prompt.is_null() {
        call_void(|| drop(Box::from_raw(prompt)));
    }
}
