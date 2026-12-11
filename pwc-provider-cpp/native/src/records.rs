//! Backend records, prompts' parts and Provider records: Rust values and their C views.

use pwc_provider::backend::{
    AccountInfo, AddressRecord, Balance, CreateRequest, CreatedPsbt, SyncStatus, TransactionRecord, Utxo, WalletInfo,
    WalletKind, WalletState,
};
use pwc_provider::balance::Components;
use pwc_provider::prompt::{Delegation, PeerInfo, RemotePeer, Requester};
use pwc_provider::provider::PairedClient;
use pwc_provider::types::{
    Address, GrantConstraints, Hash256, Hex, MessageFormat, Network, PositiveSats, Sats, ScriptType, SignedSats,
};
use serde_json::Value;

use crate::convert::*;
use crate::ffi::*;
use crate::Result;

/// The values of the C enumerations, in their order.
pub const WALLET_KINDS: [WalletKind; 5] = [
    WalletKind::Software,
    WalletKind::Hardware,
    WalletKind::Multisig,
    WalletKind::WatchOnly,
    WalletKind::Other,
];
pub const WALLET_STATES: [WalletState; 4] = [
    WalletState::Ready,
    WalletState::Locked,
    WalletState::Syncing,
    WalletState::Unavailable,
];
pub const SCRIPT_TYPES: [ScriptType; 2] = [ScriptType::P2wpkh, ScriptType::P2pkh];
pub const MESSAGE_FORMATS: [MessageFormat; 3] = [
    MessageFormat::Bip322Simple,
    MessageFormat::Bip322Full,
    MessageFormat::Legacy,
];
pub const SYNC_STATES: [&str; 4] = ["synced", "syncing", "offline", "unknown"];
pub const ADDRESS_ROLES: [&str; 3] = ["receive", "change", "unknown"];
pub const ADDRESS_STATES: [&str; 3] = ["unused", "used", "unknown"];
pub const UTXO_RESTRICTIONS: [&str; 5] = ["frozen", "locked", "immature", "unconfirmed", "unknown"];
pub const TRANSACTION_STATUSES: [&str; 6] = [
    "unconfirmed",
    "confirmed",
    "conflicted",
    "replaced",
    "dropped",
    "unknown",
];
pub const GRANT_STATUSES: [&str; 3] = ["active", "revoked", "expired"];

fn network(s: &str) -> Result<String> {
    parse::<Network>(s).map(|n| n.0)
}

// ---------------------------------------------------------------------------------------------------------
// Rust to C

pub fn wallet_info(a: &mut Arena, w: &WalletInfo) -> pwc_wallet_info {
    pwc_wallet_info {
        wallet_id: a.str(w.wallet_id.as_str()),
        display_name: a.str(w.display_name.as_str()),
        network: a.str(&w.network),
        kind: enum_value(&w.kind, &WALLET_KINDS),
        state: enum_value(&w.state, &WALLET_STATES),
        account_ids: a.strs(&w.account_ids.iter().map(|i| i.as_str()).collect::<Vec<_>>()),
    }
}

pub fn account_info(a: &mut Arena, i: &AccountInfo) -> pwc_account_info {
    pwc_account_info {
        account_id: a.str(i.account_id.as_str()),
        wallet_id: a.str(i.wallet_id.as_str()),
        display_name: a.str(i.display_name.as_str()),
        network: a.str(&i.network),
        can_sign: i.can_sign,
        script_type: enum_value(&i.script_type, &SCRIPT_TYPES),
        methods: a.strs(&i.methods),
    }
}

pub fn balance(a: &mut Arena, b: &Balance) -> pwc_balance {
    let c = &b.components;
    pwc_balance {
        account_id: a.str(b.account_id.as_str()),
        network: a.str(&b.network),
        confirmed_sats: c.confirmed_sats.0,
        pending_self_sats: c.pending_self_sats.0,
        pending_external_sats: c.pending_external_sats.0,
        pending_outgoing_sats: c.pending_outgoing_sats.0,
        unconfirmed_delta_sats: c.unconfirmed_delta_sats.0,
        spendable_sats: c.spendable_sats.0,
        locked_sats: c.locked_sats.0,
        immature_sats: c.immature_sats.0,
        updated_at_ms: millis(b.updated_at),
        sync_state: enum_value(&b.sync.state, &SYNC_STATES),
        has_tip_height: b.sync.tip_height.is_some(),
        tip_height: b.sync.tip_height.unwrap_or(0),
    }
}

pub fn address_record(a: &mut Arena, r: &AddressRecord) -> pwc_address_record {
    pwc_address_record {
        account_id: a.str(r.account_id.as_str()),
        network: a.str(&r.network),
        address: a.str(&r.address),
        role: enum_value(&r.role, &ADDRESS_ROLES),
        state: enum_value(&r.state, &ADDRESS_STATES),
        label: a.opt_str(r.label.as_ref().map(|l| l.as_str())),
    }
}

pub fn utxo(a: &mut Arena, u: &Utxo) -> pwc_utxo {
    let restrictions: Vec<i32> = u
        .restrictions
        .iter()
        .map(|r| enum_value(r, &UTXO_RESTRICTIONS))
        .collect();
    let (restrictions, restrictions_len) = a.vec(restrictions);
    pwc_utxo {
        txid: a.str(u.txid.as_str()),
        vout: u.vout,
        account_id: a.str(u.account_id.as_str()),
        network: a.str(&u.network),
        value_sats: u.value_sats.0,
        confirmations: u.confirmations,
        has_block_height: u.block_height.is_some(),
        block_height: u.block_height.unwrap_or(0),
        address: a.str(&u.address),
        script_pub_key: a.bytes(u.script_pub_key.0.clone()),
        spendable: u.spendable,
        restrictions,
        restrictions_len,
        is_change: u.is_change,
    }
}

pub fn transaction_record(a: &mut Arena, r: &TransactionRecord) -> pwc_transaction_record {
    pwc_transaction_record {
        account_id: a.str(r.account_id.as_str()),
        network: a.str(&r.network),
        txid: a.str(r.txid.as_str()),
        status: enum_value(&r.status, &TRANSACTION_STATUSES),
        confirmations: r.confirmations,
        has_block_height: r.block_height.is_some(),
        block_height: r.block_height.unwrap_or(0),
        has_first_seen_at: r.first_seen_at.is_some(),
        first_seen_at_ms: r.first_seen_at.map_or(0, millis),
        has_confirmed_at: r.confirmed_at.is_some(),
        confirmed_at_ms: r.confirmed_at.map_or(0, millis),
        net_change_sats: r.net_change_sats.0,
        has_fee_sats: r.fee_sats.is_some(),
        fee_sats: r.fee_sats.map_or(0, |f| f.0),
        replaced_by_txid: a.opt_str(r.replaced_by_txid.as_ref().map(|h| h.as_str())),
    }
}

pub fn txout(a: &mut Arena, value: u64, script: &[u8]) -> pwc_txout {
    pwc_txout {
        value_sats: value,
        script_pub_key: a.bytes(script.to_vec()),
    }
}

pub fn create_request(a: &mut Arena, r: &CreateRequest) -> pwc_create_request {
    let outputs: Vec<pwc_txout> = r.outputs.iter().map(|(s, v)| txout(a, *v, s.as_bytes())).collect();
    let (outputs, outputs_len) = a.vec(outputs);
    pwc_create_request {
        outputs,
        outputs_len,
        fee_rate: r.fee_rate,
        has_selected: r.selected.is_some(),
        selected: a.outpoints(r.selected.iter().flatten()),
        replaceable: r.replaceable,
    }
}

pub fn created_psbt(a: &mut Arena, c: &CreatedPsbt) -> pwc_created_psbt {
    pwc_created_psbt {
        psbt: a.bytes(c.psbt.serialize()),
        fee: c.fee,
        vsize: c.vsize,
        change_output_indexes: a.u32s(c.change_output_indexes.clone()),
        inputs: a.outpoints(&c.inputs),
    }
}

pub fn peer_info(a: &mut Arena, p: &PeerInfo) -> pwc_peer_info {
    pwc_peer_info {
        has_pid: p.pid.is_some(),
        pid: p.pid.unwrap_or(0),
        executable: a.opt_str(p.executable.as_ref().map(|e| e.to_string_lossy()).as_deref()),
    }
}

pub fn remote_peer(a: &mut Arena, p: Option<&RemotePeer>) -> *const pwc_remote_peer {
    match p {
        Some(p) => {
            let r = pwc_remote_peer {
                client_key: a.str(&p.client_key),
                relays: a.strs(&p.relays),
            };
            a.keep(r)
        }
        None => std::ptr::null(),
    }
}

fn delegation(a: &mut Arena, d: Option<&Delegation>) -> *const pwc_delegation {
    match d {
        Some(d) => {
            let v = pwc_delegation {
                origin: a.str(&d.origin),
                is_private: d.private,
                via_client_id: a.str(d.via_client_id.as_str()),
                via_name: a.str(d.via_name.as_str()),
            };
            a.keep(v)
        }
        None => std::ptr::null(),
    }
}

pub fn requester(a: &mut Arena, r: &Requester) -> pwc_requester {
    pwc_requester {
        client_id: a.str(r.client_id.as_str()),
        claimed_name: a.str(r.claimed_name.as_str()),
        peer: peer_info(a, &r.peer),
        remote: remote_peer(a, r.remote.as_ref()),
        delegation: delegation(a, r.delegation.as_ref()),
    }
}

pub fn constraints(a: &mut Arena, c: Option<&GrantConstraints>) -> *const pwc_grant_constraints {
    match c {
        Some(c) => a.keep(pwc_grant_constraints {
            has_max_amount_sats_per_request: c.max_amount_sats_per_request.is_some(),
            max_amount_sats_per_request: c.max_amount_sats_per_request.map_or(0, |m| m.0),
            has_valid_until: c.valid_until.is_some(),
            valid_until_ms: c.valid_until.map_or(0, millis),
        }),
        None => std::ptr::null(),
    }
}

pub fn paired_client(a: &mut Arena, c: &PairedClient) -> pwc_paired_client {
    pwc_paired_client {
        client_id: a.str(c.client_id.as_str()),
        claimed_name: a.str(c.claimed_name.as_str()),
        claimed_description: a.opt_str(c.claimed_description.as_ref().map(|d| d.as_str())),
        paired_at_ms: millis(c.paired_at),
        last_connected_at_ms: millis(c.last_connected_at),
        peer: peer_info(a, &c.peer),
        remote: remote_peer(a, c.remote.as_ref()),
        delegator: c.delegator,
    }
}

fn json_strings(v: &Value) -> Vec<&str> {
    v.as_array()
        .map(|items| items.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

fn json_millis(v: &Value) -> Result<Option<i64>> {
    match v {
        Value::Null => Ok(None),
        v => serde_json::from_value(v.clone())
            .map(|t| Some(millis(t)))
            .map_err(invalid),
    }
}

/// A grant JSON object of `Provider::grants`.
pub fn grant(a: &mut Arena, g: &Value) -> Result<pwc_grant> {
    let text = |k: &str| g[k].as_str().unwrap_or_default();
    let expires = json_millis(&g["expires_at"])?;
    let constraints = match g.get("constraints") {
        Some(c) => {
            let c: GrantConstraints = serde_json::from_value(c.clone()).map_err(invalid)?;
            constraints(a, Some(&c))
        }
        None => std::ptr::null(),
    };
    Ok(pwc_grant {
        grant_id: a.str(text("grant_id")),
        client_id: a.str(text("client_id")),
        network: a.str(text("network")),
        scopes: a.strs(&json_strings(&g["scopes"])),
        wallet_ids: a.strs(&json_strings(&g["wallet_ids"])),
        account_ids: a.strs(&json_strings(&g["account_ids"])),
        created_at_ms: json_millis(&g["created_at"])?.unwrap_or(0),
        has_expires_at: expires.is_some(),
        expires_at_ms: expires.unwrap_or(0),
        status: enum_value(&text("status"), &GRANT_STATUSES),
        constraints,
    })
}

// ---------------------------------------------------------------------------------------------------------
// C to Rust

pub unsafe fn from_wallet_info(w: &pwc_wallet_info) -> Result<WalletInfo> {
    Ok(WalletInfo {
        wallet_id: parse(str_arg(w.wallet_id, "wallet_id")?)?,
        display_name: parse(str_arg(w.display_name, "display_name")?)?,
        network: network(str_arg(w.network, "network")?)?,
        kind: enum_arg(w.kind, &WALLET_KINDS, "kind")?,
        state: enum_arg(w.state, &WALLET_STATES, "state")?,
        account_ids: parse_all(&strings_arg(w.account_ids, "account_ids")?)?,
    })
}

pub unsafe fn from_account_info(i: &pwc_account_info) -> Result<AccountInfo> {
    let methods = strings_arg(i.methods, "methods")?
        .iter()
        .filter_map(|m| {
            pwc_provider::methods::METHODS
                .iter()
                .find(|s| s.name == m)
                .map(|s| s.name)
        })
        .collect();
    Ok(AccountInfo {
        account_id: parse(str_arg(i.account_id, "account_id")?)?,
        wallet_id: parse(str_arg(i.wallet_id, "wallet_id")?)?,
        display_name: parse(str_arg(i.display_name, "display_name")?)?,
        network: network(str_arg(i.network, "network")?)?,
        can_sign: i.can_sign,
        script_type: enum_arg(i.script_type, &SCRIPT_TYPES, "script_type")?,
        methods,
    })
}

pub unsafe fn from_balance(b: &pwc_balance) -> Result<Balance> {
    Ok(Balance {
        account_id: parse(str_arg(b.account_id, "account_id")?)?,
        network: network(str_arg(b.network, "network")?)?,
        components: Components {
            confirmed_sats: Sats(b.confirmed_sats),
            pending_self_sats: Sats(b.pending_self_sats),
            pending_external_sats: Sats(b.pending_external_sats),
            pending_outgoing_sats: Sats(b.pending_outgoing_sats),
            unconfirmed_delta_sats: SignedSats(b.unconfirmed_delta_sats),
            spendable_sats: Sats(b.spendable_sats),
            locked_sats: Sats(b.locked_sats),
            immature_sats: Sats(b.immature_sats),
        },
        updated_at: timestamp(b.updated_at_ms)?,
        sync: SyncStatus {
            state: enum_arg(b.sync_state, &SYNC_STATES, "sync_state")?,
            tip_height: b.has_tip_height.then_some(b.tip_height),
        },
    })
}

pub unsafe fn from_address_record(r: &pwc_address_record) -> Result<AddressRecord> {
    Ok(AddressRecord {
        account_id: parse(str_arg(r.account_id, "account_id")?)?,
        network: network(str_arg(r.network, "network")?)?,
        address: parse::<Address>(str_arg(r.address, "address")?)?.0,
        role: enum_arg(r.role, &ADDRESS_ROLES, "role")?,
        state: enum_arg(r.state, &ADDRESS_STATES, "state")?,
        label: opt_str_arg(r.label, "label")?.map(parse).transpose()?,
    })
}

pub unsafe fn from_utxo(u: &pwc_utxo) -> Result<Utxo> {
    let restrictions = slice_arg(u.restrictions, u.restrictions_len, "restrictions")?
        .iter()
        .map(|r| enum_arg(*r, &UTXO_RESTRICTIONS, "restriction"))
        .collect::<Result<_>>()?;
    Ok(Utxo {
        txid: parse::<Hash256>(str_arg(u.txid, "txid")?)?,
        vout: u.vout,
        account_id: parse(str_arg(u.account_id, "account_id")?)?,
        network: network(str_arg(u.network, "network")?)?,
        value_sats: Sats(u.value_sats),
        confirmations: u.confirmations,
        block_height: u.has_block_height.then_some(u.block_height),
        address: parse::<Address>(str_arg(u.address, "address")?)?.0,
        script_pub_key: Hex(bytes_arg(u.script_pub_key, "script_pub_key")?.to_vec()),
        spendable: u.spendable,
        restrictions,
        is_change: u.is_change,
    })
}

pub unsafe fn from_transaction_record(r: &pwc_transaction_record) -> Result<TransactionRecord> {
    Ok(TransactionRecord {
        account_id: parse(str_arg(r.account_id, "account_id")?)?,
        network: network(str_arg(r.network, "network")?)?,
        txid: parse(str_arg(r.txid, "txid")?)?,
        status: enum_arg(r.status, &TRANSACTION_STATUSES, "status")?,
        confirmations: r.confirmations,
        block_height: r.has_block_height.then_some(r.block_height),
        first_seen_at: opt_timestamp(r.has_first_seen_at, r.first_seen_at_ms)?,
        confirmed_at: opt_timestamp(r.has_confirmed_at, r.confirmed_at_ms)?,
        net_change_sats: SignedSats(r.net_change_sats),
        fee_sats: r.has_fee_sats.then_some(Sats(r.fee_sats)),
        replaced_by_txid: opt_str_arg(r.replaced_by_txid, "replaced_by_txid")?
            .map(parse)
            .transpose()?,
    })
}

pub unsafe fn from_txout(t: &pwc_txout) -> Result<bitcoin::TxOut> {
    Ok(bitcoin::TxOut {
        value: bitcoin::Amount::from_sat(t.value_sats),
        script_pubkey: bitcoin::ScriptBuf::from_bytes(bytes_arg(t.script_pub_key, "script_pub_key")?.to_vec()),
    })
}

pub unsafe fn from_create_request(r: &pwc_create_request) -> Result<CreateRequest> {
    let outputs = slice_arg(r.outputs, r.outputs_len, "outputs")?
        .iter()
        .map(|o| from_txout(o).map(|t| (t.script_pubkey, t.value.to_sat())))
        .collect::<Result<_>>()?;
    Ok(CreateRequest {
        outputs,
        fee_rate: r.fee_rate,
        selected: r
            .has_selected
            .then(|| outpoints_arg(r.selected, "selected"))
            .transpose()?,
        replaceable: r.replaceable,
    })
}

pub fn psbt(b: &[u8]) -> Result<bitcoin::Psbt> {
    bitcoin::Psbt::deserialize(b).map_err(invalid)
}

pub unsafe fn from_created_psbt(c: &pwc_created_psbt) -> Result<CreatedPsbt> {
    Ok(CreatedPsbt {
        psbt: psbt(bytes_arg(c.psbt, "psbt")?)?,
        fee: c.fee,
        vsize: c.vsize,
        change_output_indexes: u32s_arg(c.change_output_indexes, "change_output_indexes")?,
        inputs: outpoints_arg(c.inputs, "inputs")?,
    })
}

pub unsafe fn from_constraints(c: *const pwc_grant_constraints) -> Result<Option<GrantConstraints>> {
    let Some(c) = c.as_ref() else {
        return Ok(None);
    };
    Ok(Some(GrantConstraints {
        max_amount_sats_per_request: c
            .has_max_amount_sats_per_request
            .then(|| parse::<PositiveSats>(&c.max_amount_sats_per_request.to_string()))
            .transpose()?,
        valid_until: opt_timestamp(c.has_valid_until, c.valid_until_ms)?,
    }))
}
