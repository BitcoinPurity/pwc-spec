//! Backend data types: the Rust records of `pwc_provider::backend` and their JavaScript objects.

use napi::bindgen_prelude::Uint8Array;
use napi_derive::napi;
use pwc_provider::backend::{
    AccountInfo, AddressRecord, Balance, CreateRequest, CreatedPsbt, SyncStatus, TransactionRecord, Utxo, WalletInfo,
    WalletKind, WalletState,
};
use pwc_provider::balance::Components;
use pwc_provider::types::{Address, Hex, Network, Sats, SignedSats};

use crate::convert::*;

/// The values of the `&'static str` fields, as in the strict schema.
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

#[napi(object, use_nullable = true)]
pub struct JsWalletInfo {
    pub wallet_id: String,
    pub display_name: String,
    pub network: String,
    pub kind: String,
    pub state: String,
    pub account_ids: Vec<String>,
}

#[napi(object, use_nullable = true)]
pub struct JsAccountInfo {
    pub account_id: String,
    pub wallet_id: String,
    pub display_name: String,
    pub network: String,
    pub can_sign: bool,
    pub script_type: String,
    pub methods: Vec<String>,
}

#[napi(object, use_nullable = true)]
pub struct JsBalanceComponents {
    pub confirmed_sats: f64,
    pub pending_self_sats: f64,
    pub pending_external_sats: f64,
    pub pending_outgoing_sats: f64,
    pub unconfirmed_delta_sats: f64,
    pub spendable_sats: f64,
    pub locked_sats: f64,
    pub immature_sats: f64,
}

#[napi(object, use_nullable = true)]
pub struct JsSyncStatus {
    pub state: String,
    pub tip_height: Option<f64>,
}

#[napi(object, use_nullable = true)]
pub struct JsBalance {
    pub account_id: String,
    pub network: String,
    pub components: JsBalanceComponents,
    pub updated_at: Time,
    pub sync: JsSyncStatus,
}

#[napi(object, use_nullable = true)]
pub struct JsAddressRecord {
    pub account_id: String,
    pub network: String,
    pub address: String,
    pub role: String,
    pub state: String,
    pub label: Option<String>,
}

#[napi(object, use_nullable = true)]
pub struct JsUtxo {
    pub txid: String,
    pub vout: f64,
    pub account_id: String,
    pub network: String,
    pub value_sats: f64,
    pub confirmations: f64,
    pub block_height: Option<f64>,
    pub address: String,
    pub script_pub_key: Uint8Array,
    pub spendable: bool,
    pub restrictions: Vec<String>,
    pub is_change: bool,
}

#[napi(object, use_nullable = true)]
pub struct JsTransactionRecord {
    pub account_id: String,
    pub network: String,
    pub txid: String,
    pub status: String,
    pub confirmations: f64,
    pub block_height: Option<f64>,
    pub first_seen_at: Option<Time>,
    pub confirmed_at: Option<Time>,
    pub net_change_sats: f64,
    pub fee_sats: Option<f64>,
    pub replaced_by_txid: Option<String>,
}

#[napi(object, use_nullable = true)]
pub struct JsOutPoint {
    pub txid: String,
    pub vout: f64,
}

#[napi(object, use_nullable = true)]
pub struct JsTxOut {
    pub value_sats: f64,
    pub script_pub_key: Uint8Array,
}

#[napi(object, use_nullable = true)]
pub struct JsCreateRequest {
    pub outputs: Vec<JsTxOut>,
    pub fee_rate: f64,
    pub selected: Option<Vec<JsOutPoint>>,
    pub replaceable: bool,
}

#[napi(object, use_nullable = true)]
pub struct JsCreatedPsbt {
    pub psbt: Uint8Array,
    pub fee: f64,
    pub vsize: f64,
    pub change_output_indexes: Vec<f64>,
    pub inputs: Vec<JsOutPoint>,
}

#[napi(object, use_nullable = true)]
pub struct JsSignedPsbt {
    pub psbt: Uint8Array,
    pub signed_inputs: Vec<f64>,
}

// ---------------------------------------------------------------------------------------------------------
// Rust to JavaScript

pub fn wallet_info(w: &WalletInfo) -> JsWalletInfo {
    JsWalletInfo {
        wallet_id: w.wallet_id.to_string(),
        display_name: w.display_name.to_string(),
        network: w.network.clone(),
        kind: name(&w.kind),
        state: name(&w.state),
        account_ids: w.account_ids.iter().map(|a| a.to_string()).collect(),
    }
}

pub fn account_info(a: &AccountInfo) -> JsAccountInfo {
    JsAccountInfo {
        account_id: a.account_id.to_string(),
        wallet_id: a.wallet_id.to_string(),
        display_name: a.display_name.to_string(),
        network: a.network.clone(),
        can_sign: a.can_sign,
        script_type: name(&a.script_type),
        methods: a.methods.iter().map(|m| m.to_string()).collect(),
    }
}

pub fn balance(b: &Balance) -> JsBalance {
    let c = &b.components;
    JsBalance {
        account_id: b.account_id.to_string(),
        network: b.network.clone(),
        components: JsBalanceComponents {
            confirmed_sats: c.confirmed_sats.0 as f64,
            pending_self_sats: c.pending_self_sats.0 as f64,
            pending_external_sats: c.pending_external_sats.0 as f64,
            pending_outgoing_sats: c.pending_outgoing_sats.0 as f64,
            unconfirmed_delta_sats: c.unconfirmed_delta_sats.0 as f64,
            spendable_sats: c.spendable_sats.0 as f64,
            locked_sats: c.locked_sats.0 as f64,
            immature_sats: c.immature_sats.0 as f64,
        },
        updated_at: Time(b.updated_at),
        sync: JsSyncStatus {
            state: b.sync.state.to_string(),
            tip_height: b.sync.tip_height.map(f64::from),
        },
    }
}

pub fn address_record(a: &AddressRecord) -> JsAddressRecord {
    JsAddressRecord {
        account_id: a.account_id.to_string(),
        network: a.network.clone(),
        address: a.address.clone(),
        role: a.role.to_string(),
        state: a.state.to_string(),
        label: a.label.as_ref().map(|l| l.to_string()),
    }
}

pub fn utxo(u: &Utxo) -> JsUtxo {
    JsUtxo {
        txid: u.txid.to_string(),
        vout: u.vout.into(),
        account_id: u.account_id.to_string(),
        network: u.network.clone(),
        value_sats: u.value_sats.0 as f64,
        confirmations: u.confirmations.into(),
        block_height: u.block_height.map(f64::from),
        address: u.address.clone(),
        script_pub_key: u.script_pub_key.0.clone().into(),
        spendable: u.spendable,
        restrictions: u.restrictions.iter().map(|r| r.to_string()).collect(),
        is_change: u.is_change,
    }
}

pub fn transaction_record(r: &TransactionRecord) -> JsTransactionRecord {
    JsTransactionRecord {
        account_id: r.account_id.to_string(),
        network: r.network.clone(),
        txid: r.txid.to_string(),
        status: r.status.to_string(),
        confirmations: r.confirmations.into(),
        block_height: r.block_height.map(f64::from),
        first_seen_at: r.first_seen_at.map(Time),
        confirmed_at: r.confirmed_at.map(Time),
        net_change_sats: r.net_change_sats.0 as f64,
        fee_sats: r.fee_sats.map(|f| f.0 as f64),
        replaced_by_txid: r.replaced_by_txid.as_ref().map(|h| h.to_string()),
    }
}

pub fn outpoint(o: &bitcoin::OutPoint) -> JsOutPoint {
    JsOutPoint {
        txid: o.txid.to_string(),
        vout: o.vout.into(),
    }
}

pub fn outpoints<'a>(items: impl IntoIterator<Item = &'a bitcoin::OutPoint>) -> Vec<JsOutPoint> {
    items.into_iter().map(outpoint).collect()
}

pub fn txout(value: u64, script: &bitcoin::Script) -> JsTxOut {
    JsTxOut {
        value_sats: value as f64,
        script_pub_key: script.to_bytes().into(),
    }
}

pub fn create_request(r: &CreateRequest) -> JsCreateRequest {
    JsCreateRequest {
        outputs: r.outputs.iter().map(|(s, v)| txout(*v, s)).collect(),
        fee_rate: r.fee_rate as f64,
        selected: r.selected.as_ref().map(outpoints),
        replaceable: r.replaceable,
    }
}

pub fn created_psbt(c: &CreatedPsbt) -> JsCreatedPsbt {
    JsCreatedPsbt {
        psbt: c.psbt.serialize().into(),
        fee: c.fee as f64,
        vsize: c.vsize as f64,
        change_output_indexes: c.change_output_indexes.iter().map(|i| f64::from(*i)).collect(),
        inputs: outpoints(&c.inputs),
    }
}

pub fn signed_psbt(psbt: &bitcoin::Psbt, signed: &[u32]) -> JsSignedPsbt {
    JsSignedPsbt {
        psbt: psbt.serialize().into(),
        signed_inputs: signed.iter().map(|i| f64::from(*i)).collect(),
    }
}

// ---------------------------------------------------------------------------------------------------------
// JavaScript to Rust

pub fn wallet_kind(s: &str) -> Result<WalletKind> {
    Ok(match s {
        "software" => WalletKind::Software,
        "hardware" => WalletKind::Hardware,
        "multisig" => WalletKind::Multisig,
        "watch_only" => WalletKind::WatchOnly,
        "other" => WalletKind::Other,
        _ => return Err(invalid(format!("unexpected wallet kind {s:?}"))),
    })
}

pub fn wallet_state(s: &str) -> Result<WalletState> {
    Ok(match s {
        "ready" => WalletState::Ready,
        "locked" => WalletState::Locked,
        "syncing" => WalletState::Syncing,
        "unavailable" => WalletState::Unavailable,
        _ => return Err(invalid(format!("unexpected wallet state {s:?}"))),
    })
}

fn network(s: String) -> Result<String> {
    Ok(parse::<Network>(s)?.0)
}

fn sats(v: f64, what: &str) -> Result<Sats> {
    Ok(Sats(uint(v, what)?))
}

pub fn from_wallet_info(w: JsWalletInfo) -> Result<WalletInfo> {
    Ok(WalletInfo {
        wallet_id: parse(w.wallet_id)?,
        display_name: parse(w.display_name)?,
        network: network(w.network)?,
        kind: wallet_kind(&w.kind)?,
        state: wallet_state(&w.state)?,
        account_ids: parse_all(w.account_ids)?,
    })
}

pub fn from_account_info(a: JsAccountInfo) -> Result<AccountInfo> {
    let methods = a
        .methods
        .iter()
        .filter_map(|m| {
            pwc_provider::methods::METHODS
                .iter()
                .find(|s| s.name == m)
                .map(|s| s.name)
        })
        .collect();
    Ok(AccountInfo {
        account_id: parse(a.account_id)?,
        wallet_id: parse(a.wallet_id)?,
        display_name: parse(a.display_name)?,
        network: network(a.network)?,
        can_sign: a.can_sign,
        script_type: parse(a.script_type)?,
        methods,
    })
}

pub fn from_balance(b: JsBalance) -> Result<Balance> {
    let c = b.components;
    let components = Components {
        confirmed_sats: sats(c.confirmed_sats, "confirmedSats")?,
        pending_self_sats: sats(c.pending_self_sats, "pendingSelfSats")?,
        pending_external_sats: sats(c.pending_external_sats, "pendingExternalSats")?,
        pending_outgoing_sats: sats(c.pending_outgoing_sats, "pendingOutgoingSats")?,
        unconfirmed_delta_sats: SignedSats(int(c.unconfirmed_delta_sats, "unconfirmedDeltaSats")?),
        spendable_sats: sats(c.spendable_sats, "spendableSats")?,
        locked_sats: sats(c.locked_sats, "lockedSats")?,
        immature_sats: sats(c.immature_sats, "immatureSats")?,
    };
    Ok(Balance {
        account_id: parse(b.account_id)?,
        network: network(b.network)?,
        components,
        updated_at: b.updated_at.0,
        sync: SyncStatus {
            state: static_str(&b.sync.state, &SYNC_STATES)?,
            tip_height: opt_u32(b.sync.tip_height, "tipHeight")?,
        },
    })
}

pub fn from_address_record(a: JsAddressRecord) -> Result<AddressRecord> {
    Ok(AddressRecord {
        account_id: parse(a.account_id)?,
        network: network(a.network)?,
        address: parse::<Address>(a.address)?.0,
        role: static_str(&a.role, &ADDRESS_ROLES)?,
        state: static_str(&a.state, &ADDRESS_STATES)?,
        label: a.label.map(parse).transpose()?,
    })
}

pub fn from_utxo(u: JsUtxo) -> Result<Utxo> {
    Ok(Utxo {
        txid: parse(u.txid)?,
        vout: u32_of(u.vout, "vout")?,
        account_id: parse(u.account_id)?,
        network: network(u.network)?,
        value_sats: sats(u.value_sats, "valueSats")?,
        confirmations: u32_of(u.confirmations, "confirmations")?,
        block_height: opt_u32(u.block_height, "blockHeight")?,
        address: parse::<Address>(u.address)?.0,
        script_pub_key: Hex(u.script_pub_key.to_vec()),
        spendable: u.spendable,
        restrictions: u
            .restrictions
            .iter()
            .map(|r| static_str(r, &UTXO_RESTRICTIONS))
            .collect::<Result<_>>()?,
        is_change: u.is_change,
    })
}

pub fn from_transaction_record(r: JsTransactionRecord) -> Result<TransactionRecord> {
    Ok(TransactionRecord {
        account_id: parse(r.account_id)?,
        network: network(r.network)?,
        txid: parse(r.txid)?,
        status: static_str(&r.status, &TRANSACTION_STATUSES)?,
        confirmations: u32_of(r.confirmations, "confirmations")?,
        block_height: opt_u32(r.block_height, "blockHeight")?,
        first_seen_at: r.first_seen_at.map(|t| t.0),
        confirmed_at: r.confirmed_at.map(|t| t.0),
        net_change_sats: SignedSats(int(r.net_change_sats, "netChangeSats")?),
        fee_sats: r.fee_sats.map(|f| sats(f, "feeSats")).transpose()?,
        replaced_by_txid: r.replaced_by_txid.map(parse).transpose()?,
    })
}

pub fn from_outpoint(o: JsOutPoint) -> Result<bitcoin::OutPoint> {
    Ok(bitcoin::OutPoint {
        txid: txid(&o.txid)?,
        vout: u32_of(o.vout, "vout")?,
    })
}

pub fn from_outpoints(items: Vec<JsOutPoint>) -> Result<Vec<bitcoin::OutPoint>> {
    items.into_iter().map(from_outpoint).collect()
}

pub fn from_txout(o: JsTxOut) -> Result<bitcoin::TxOut> {
    Ok(bitcoin::TxOut {
        value: bitcoin::Amount::from_sat(uint(o.value_sats, "valueSats")?),
        script_pubkey: bitcoin::ScriptBuf::from_bytes(o.script_pub_key.to_vec()),
    })
}

pub fn from_create_request(r: JsCreateRequest) -> Result<CreateRequest> {
    let mut outputs = Vec::new();
    for o in r.outputs {
        let out = from_txout(o)?;
        outputs.push((out.script_pubkey, out.value.to_sat()));
    }
    Ok(CreateRequest {
        outputs,
        fee_rate: uint(r.fee_rate, "feeRate")?,
        selected: r.selected.map(from_outpoints).transpose()?,
        replaceable: r.replaceable,
    })
}

pub fn psbt(bytes: &[u8]) -> Result<bitcoin::Psbt> {
    bitcoin::Psbt::deserialize(bytes).map_err(|e| invalid(format!("invalid PSBT: {e}")))
}

pub fn indexes(items: Vec<f64>, what: &str) -> Result<Vec<u32>> {
    items.into_iter().map(|i| u32_of(i, what)).collect()
}

pub fn from_created_psbt(c: JsCreatedPsbt) -> Result<CreatedPsbt> {
    Ok(CreatedPsbt {
        psbt: psbt(&c.psbt)?,
        fee: uint(c.fee, "fee")?,
        vsize: uint(c.vsize, "vsize")?,
        change_output_indexes: indexes(c.change_output_indexes, "changeOutputIndexes")?,
        inputs: from_outpoints(c.inputs)?,
    })
}

/// A `SignedPsbt` as the PSBT and the indexes of the inputs that gained a signature.
pub fn from_signed_psbt(s: JsSignedPsbt) -> Result<(bitcoin::Psbt, Vec<u32>)> {
    Ok((psbt(&s.psbt)?, indexes(s.signed_inputs, "signedInputs")?))
}
