//! The in-memory backend: simulation controls and backend methods.

#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_void};
use std::sync::Arc;

use pwc_provider::backend::{Reserved, WalletBackend};
use pwc_provider::error::PwcError;
use pwc_provider::memory::MemoryBackend;
use pwc_provider::types::{Id, Text};

use crate::convert::*;
use crate::ffi::*;
use crate::records::*;
use crate::{call, call_void, Error, Result};

pub struct pwc_memory(pub Arc<MemoryBackend>);

#[no_mangle]
pub extern "C" fn pwc_memory_demo() -> *mut pwc_memory {
    let mut out = std::ptr::null_mut();
    call_void(|| out = Box::into_raw(Box::new(pwc_memory(Arc::new(MemoryBackend::demo())))));
    out
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_free(memory: *mut pwc_memory) {
    if !memory.is_null() {
        call_void(|| drop(Box::from_raw(memory)));
    }
}

/// Runs `f` on the backend of `memory`.
unsafe fn with(memory: *const pwc_memory, f: impl FnOnce(&MemoryBackend) -> Result<()>) -> pwc_status {
    call(|| f(&ref_arg(memory, "memory")?.0))
}

unsafe fn id(p: *const c_char, name: &str) -> Result<Id> {
    parse(str_arg(p, name)?)
}

fn pwc<T>(r: std::result::Result<T, PwcError>) -> Result<T> {
    r.map_err(Error::Pwc)
}

unsafe fn reserved(o: pwc_outpoints) -> Result<Reserved> {
    Ok(outpoints_arg(o, "reserved")?.into_iter().collect())
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_add_wallet(
    memory: *const pwc_memory,
    wallet_id: *const c_char,
    name: *const c_char,
    network: *const c_char,
    kind: i32,
) -> pwc_status {
    with(memory, |b| {
        let wallet = id(wallet_id, "wallet_id")?;
        let name: Text = parse(str_arg(name, "name")?)?;
        let kind = enum_arg(kind, &WALLET_KINDS, "kind")?;
        b.add_wallet(wallet.as_str(), name.as_str(), str_arg(network, "network")?, kind);
        Ok(())
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_add_account(
    memory: *const pwc_memory,
    wallet_id: *const c_char,
    account_id: *const c_char,
    name: *const c_char,
    script_type: i32,
    can_sign: bool,
) -> pwc_status {
    with(memory, |b| {
        let wallet = id(wallet_id, "wallet_id")?;
        let account = id(account_id, "account_id")?;
        let name: Text = parse(str_arg(name, "name")?)?;
        let script_type = enum_arg(script_type, &SCRIPT_TYPES, "script_type")?;
        b.add_account(&wallet, account.as_str(), name.as_str(), script_type, can_sign);
        Ok(())
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_set_wallet_state(
    memory: *const pwc_memory,
    wallet_id: *const c_char,
    state: i32,
) -> pwc_status {
    with(memory, |b| {
        let wallet = id(wallet_id, "wallet_id")?;
        b.set_wallet_state(wallet.as_str(), enum_arg(state, &WALLET_STATES, "state")?);
        Ok(())
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_receive(
    memory: *const pwc_memory,
    account_id: *const c_char,
    value: u64,
    confirmations: u32,
    txid: *mut c_char,
) -> pwc_status {
    with(memory, |b| {
        let account = id(account_id, "account_id")?;
        write_txid(txid, &b.receive(&account, value, confirmations))
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_receive_coinbase(
    memory: *const pwc_memory,
    account_id: *const c_char,
    value: u64,
    confirmations: u32,
    txid: *mut c_char,
) -> pwc_status {
    with(memory, |b| {
        let account = id(account_id, "account_id")?;
        write_txid(txid, &b.receive_coinbase(&account, value, confirmations))
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_receive_conflicting(
    memory: *const pwc_memory,
    account_id: *const c_char,
    conflicting: *const c_char,
    value: u64,
    txid: *mut c_char,
) -> pwc_status {
    with(memory, |b| {
        let account = id(account_id, "account_id")?;
        let conflicting = txid_arg(conflicting, "conflicting")?;
        write_txid(txid, &b.receive_conflicting(&account, &conflicting, value))
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_replace(
    memory: *const pwc_memory,
    network: *const c_char,
    txid: *const c_char,
    by: *const c_char,
) -> pwc_status {
    with(memory, |b| {
        let (replaced, by) = (txid_arg(txid, "txid")?, txid_arg(by, "by")?);
        b.replace(str_arg(network, "network")?, &replaced, &by);
        Ok(())
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_drop_pending(
    memory: *const pwc_memory,
    network: *const c_char,
    txid: *const c_char,
) -> pwc_status {
    with(memory, |b| {
        let dropped = txid_arg(txid, "txid")?;
        b.drop_pending(str_arg(network, "network")?, &dropped);
        Ok(())
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_mine(memory: *const pwc_memory, network: *const c_char, blocks: u32) -> pwc_status {
    with(memory, |b| {
        b.mine(str_arg(network, "network")?, blocks);
        Ok(())
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_reorg(memory: *const pwc_memory, network: *const c_char, depth: u32) -> pwc_status {
    with(memory, |b| {
        b.reorg(str_arg(network, "network")?, depth);
        Ok(())
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_set_offline(
    memory: *const pwc_memory,
    network: *const c_char,
    offline: bool,
) -> pwc_status {
    with(memory, |b| {
        b.set_offline(str_arg(network, "network")?, offline);
        Ok(())
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_set_fee_estimate(
    memory: *const pwc_memory,
    network: *const c_char,
    has_sat_per_kvb: bool,
    sat_per_kvb: u64,
) -> pwc_status {
    with(memory, |b| {
        b.set_fee_estimate(str_arg(network, "network")?, has_sat_per_kvb.then_some(sat_per_kvb));
        Ok(())
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_spend_by_user(
    memory: *const pwc_memory,
    account_id: *const c_char,
    outpoint: *const pwc_outpoint,
    value: u64,
    txid: *mut c_char,
) -> pwc_status {
    with(memory, |b| {
        let account = id(account_id, "account_id")?;
        let outpoint = outpoint_arg(ref_arg(outpoint, "outpoint")?)?;
        write_txid(txid, &b.spend_by_user(&account, &outpoint, value))
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_tip(
    memory: *const pwc_memory,
    network: *const c_char,
    tip: *mut u32,
) -> pwc_status {
    with(memory, |b| {
        let height = b.tip(str_arg(network, "network")?);
        *out_arg(tip, "tip")? = height;
        Ok(())
    })
}

// ---------------------------------------------------------------------------------------------------------
// WalletBackend

type ItemsFn<T> = Option<unsafe extern "C" fn(*mut c_void, *const T, usize)>;
type ItemFn<T> = Option<unsafe extern "C" fn(*mut c_void, *const T)>;

unsafe fn give_items<T: 'static>(ctx: *mut c_void, f: ItemsFn<T>, items: Vec<T>) -> Result<()> {
    let f = f.ok_or_else(|| invalid("fn is NULL"))?;
    f(ctx, items.as_ptr(), items.len());
    Ok(())
}

unsafe fn give<T>(ctx: *mut c_void, f: ItemFn<T>, item: &T) -> Result<()> {
    let f = f.ok_or_else(|| invalid("fn is NULL"))?;
    f(ctx, item);
    Ok(())
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_wallets(
    memory: *const pwc_memory,
    ctx: *mut c_void,
    f: ItemsFn<pwc_wallet_info>,
) -> pwc_status {
    with(memory, |b| {
        let mut a = Arena::default();
        let items = b.wallets().iter().map(|w| wallet_info(&mut a, w)).collect();
        give_items(ctx, f, items)
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_account(
    memory: *const pwc_memory,
    account_id: *const c_char,
    ctx: *mut c_void,
    f: ItemFn<pwc_account_info>,
) -> pwc_status {
    with(memory, |b| {
        let mut a = Arena::default();
        match b.account(str_arg(account_id, "account_id")?) {
            Some(i) => give(ctx, f, &account_info(&mut a, &i)),
            None => Ok(()),
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_balance(
    memory: *const pwc_memory,
    account_id: *const c_char,
    reserved_outpoints: pwc_outpoints,
    ctx: *mut c_void,
    f: ItemFn<pwc_balance>,
) -> pwc_status {
    with(memory, |b| {
        let r = pwc(b.balance(str_arg(account_id, "account_id")?, &reserved(reserved_outpoints)?))?;
        give(ctx, f, &balance(&mut Arena::default(), &r))
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_receive_address(
    memory: *const pwc_memory,
    account_id: *const c_char,
    ctx: *mut c_void,
    f: ItemFn<pwc_address_record>,
) -> pwc_status {
    with(memory, |b| {
        let r = pwc(b.receive_address(str_arg(account_id, "account_id")?))?;
        give(ctx, f, &address_record(&mut Arena::default(), &r))
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_create_address(
    memory: *const pwc_memory,
    account_id: *const c_char,
    label: *const c_char,
    ctx: *mut c_void,
    f: ItemFn<pwc_address_record>,
) -> pwc_status {
    with(memory, |b| {
        let label: Option<Text> = opt_str_arg(label, "label")?.map(parse).transpose()?;
        let r = pwc(b.create_address(str_arg(account_id, "account_id")?, label.as_ref()))?;
        give(ctx, f, &address_record(&mut Arena::default(), &r))
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_addresses(
    memory: *const pwc_memory,
    account_id: *const c_char,
    ctx: *mut c_void,
    f: ItemsFn<pwc_address_record>,
) -> pwc_status {
    with(memory, |b| {
        let mut a = Arena::default();
        let items = b
            .addresses(str_arg(account_id, "account_id")?)
            .iter()
            .map(|r| address_record(&mut a, r))
            .collect();
        give_items(ctx, f, items)
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_utxos(
    memory: *const pwc_memory,
    account_id: *const c_char,
    reserved_outpoints: pwc_outpoints,
    ctx: *mut c_void,
    f: ItemsFn<pwc_utxo>,
) -> pwc_status {
    with(memory, |b| {
        let mut a = Arena::default();
        let utxos = pwc(b.utxos(str_arg(account_id, "account_id")?, &reserved(reserved_outpoints)?))?;
        let items = utxos.iter().map(|u| utxo(&mut a, u)).collect();
        give_items(ctx, f, items)
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_transactions(
    memory: *const pwc_memory,
    account_id: *const c_char,
    ctx: *mut c_void,
    f: ItemsFn<pwc_transaction_record>,
) -> pwc_status {
    with(memory, |b| {
        let mut a = Arena::default();
        let records = pwc(b.transactions(str_arg(account_id, "account_id")?))?;
        let items = records.iter().map(|r| transaction_record(&mut a, r)).collect();
        give_items(ctx, f, items)
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_owns_script(
    memory: *const pwc_memory,
    account_id: *const c_char,
    script_pub_key: pwc_bytes,
    owns: *mut bool,
) -> pwc_status {
    with(memory, |b| {
        let script = bitcoin::ScriptBuf::from_bytes(bytes_arg(script_pub_key, "script_pub_key")?.to_vec());
        *out_arg(owns, "owns")? = b.owns_script(str_arg(account_id, "account_id")?, &script);
        Ok(())
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_is_unspent(
    memory: *const pwc_memory,
    account_id: *const c_char,
    outpoint: *const pwc_outpoint,
    unspent: *mut bool,
) -> pwc_status {
    with(memory, |b| {
        let outpoint = outpoint_arg(ref_arg(outpoint, "outpoint")?)?;
        *out_arg(unspent, "unspent")? = b.is_unspent(str_arg(account_id, "account_id")?, &outpoint);
        Ok(())
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_fee_estimate(
    memory: *const pwc_memory,
    network: *const c_char,
    target_blocks: u64,
    has_estimate: *mut bool,
    sat_per_kvb: *mut u64,
) -> pwc_status {
    with(memory, |b| {
        let estimate = b.fee_estimate(str_arg(network, "network")?, target_blocks);
        *out_arg(has_estimate, "has_estimate")? = estimate.is_some();
        *out_arg(sat_per_kvb, "sat_per_kvb")? = estimate.unwrap_or(0);
        Ok(())
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_create_psbt(
    memory: *const pwc_memory,
    account_id: *const c_char,
    request: *const pwc_create_request,
    excluded: pwc_outpoints,
    ctx: *mut c_void,
    f: ItemFn<pwc_created_psbt>,
) -> pwc_status {
    with(memory, |b| {
        let request = from_create_request(ref_arg(request, "request")?)?;
        let excluded: Reserved = outpoints_arg(excluded, "excluded")?.into_iter().collect();
        let created = pwc(b.create_psbt(str_arg(account_id, "account_id")?, &request, &excluded))?;
        give(ctx, f, &created_psbt(&mut Arena::default(), &created))
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_owned_output(
    memory: *const pwc_memory,
    account_id: *const c_char,
    outpoint: *const pwc_outpoint,
    ctx: *mut c_void,
    f: ItemFn<pwc_txout>,
) -> pwc_status {
    with(memory, |b| {
        let outpoint = outpoint_arg(ref_arg(outpoint, "outpoint")?)?;
        match b.owned_output(str_arg(account_id, "account_id")?, &outpoint) {
            Some(o) => give(
                ctx,
                f,
                &txout(&mut Arena::default(), o.value.to_sat(), o.script_pubkey.as_bytes()),
            ),
            None => Ok(()),
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_sign_psbt(
    memory: *const pwc_memory,
    account_id: *const c_char,
    psbt_bytes: pwc_bytes,
    inputs: pwc_u32s,
    ctx: *mut c_void,
    f: ItemFn<pwc_signed_psbt>,
) -> pwc_status {
    with(memory, |b| {
        let mut psbt = psbt(bytes_arg(psbt_bytes, "psbt")?)?;
        let inputs: Vec<usize> = u32s_arg(inputs, "inputs")?.into_iter().map(|i| i as usize).collect();
        if inputs.iter().any(|&i| i >= psbt.inputs.len()) {
            return Err(invalid("an input index is out of range"));
        }
        let signed = pwc(b.sign_psbt(str_arg(account_id, "account_id")?, &mut psbt, &inputs))?;
        let mut a = Arena::default();
        let s = pwc_signed_psbt {
            psbt: a.bytes(psbt.serialize()),
            signed_inputs: a.u32s(signed),
        };
        give(ctx, f, &s)
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_sign_message(
    memory: *const pwc_memory,
    account_id: *const c_char,
    script_pub_key: pwc_bytes,
    message: pwc_str,
    format: i32,
    ctx: *mut c_void,
    f: pwc_bytes_fn,
) -> pwc_status {
    with(memory, |b| {
        let script = bitcoin::ScriptBuf::from_bytes(bytes_arg(script_pub_key, "script_pub_key")?.to_vec());
        let message = text_arg(message, "message")?;
        let format = enum_arg(format, &MESSAGE_FORMATS, "format")?;
        let signature = pwc(b.sign_message(str_arg(account_id, "account_id")?, &script, message, format))?;
        let f = f.ok_or_else(|| invalid("fn is NULL"))?;
        f(ctx, signature.as_ptr(), signature.len());
        Ok(())
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_memory_broadcast(
    memory: *const pwc_memory,
    network: *const c_char,
    transaction: pwc_bytes,
    txid: *mut c_char,
) -> pwc_status {
    with(memory, |b| {
        let tx: bitcoin::Transaction =
            bitcoin::consensus::deserialize(bytes_arg(transaction, "transaction")?).map_err(invalid)?;
        let id = pwc(b.broadcast(str_arg(network, "network")?, &tx))?;
        write_txid(txid, &id)
    })
}
