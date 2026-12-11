//! Backend data types: the Rust records of `pwc_provider::backend` and their JavaScript objects. Numbers are
//! `f64`, as JavaScript has them; an absent value is an optional property.

use std::time::SystemTime;

use pwc_provider::backend::{
    AccountInfo, AddressRecord, Balance, CreateRequest, CreatedPsbt, TransactionRecord, Utxo, WalletInfo, WalletKind,
    WalletState,
};

use crate::convert::*;
use crate::error::{invalid, Result};

/// The values of `TransactionRecord::status`, as in the strict schema.
pub const TRANSACTION_STATUSES: [&str; 6] = [
    "unconfirmed",
    "confirmed",
    "conflicted",
    "replaced",
    "dropped",
    "unknown",
];

#[derive(uniffi::Record)]
pub struct JsWalletInfo {
    pub wallet_id: String,
    pub display_name: String,
    pub network: String,
    pub kind: String,
    pub state: String,
    pub account_ids: Vec<String>,
}

#[derive(uniffi::Record)]
pub struct JsAccountInfo {
    pub account_id: String,
    pub wallet_id: String,
    pub display_name: String,
    pub network: String,
    pub can_sign: bool,
    pub script_type: String,
    pub methods: Vec<String>,
}

#[derive(uniffi::Record)]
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

#[derive(uniffi::Record)]
pub struct JsSyncStatus {
    pub state: String,
    pub tip_height: Option<f64>,
}

#[derive(uniffi::Record)]
pub struct JsBalance {
    pub account_id: String,
    pub network: String,
    pub components: JsBalanceComponents,
    pub updated_at: SystemTime,
    pub sync: JsSyncStatus,
}

#[derive(uniffi::Record)]
pub struct JsAddressRecord {
    pub account_id: String,
    pub network: String,
    pub address: String,
    pub role: String,
    pub state: String,
    pub label: Option<String>,
}

#[derive(uniffi::Record)]
pub struct JsUtxo {
    pub txid: String,
    pub vout: f64,
    pub account_id: String,
    pub network: String,
    pub value_sats: f64,
    pub confirmations: f64,
    pub block_height: Option<f64>,
    pub address: String,
    pub script_pub_key: Vec<u8>,
    pub spendable: bool,
    pub restrictions: Vec<String>,
    pub is_change: bool,
}

#[derive(uniffi::Record)]
pub struct JsTransactionRecord {
    pub account_id: String,
    pub network: String,
    pub txid: String,
    pub status: String,
    pub confirmations: f64,
    pub block_height: Option<f64>,
    pub first_seen_at: Option<SystemTime>,
    pub confirmed_at: Option<SystemTime>,
    pub net_change_sats: f64,
    pub fee_sats: Option<f64>,
    pub replaced_by_txid: Option<String>,
}

#[derive(uniffi::Record)]
pub struct JsOutPoint {
    pub txid: String,
    pub vout: f64,
}

#[derive(uniffi::Record)]
pub struct JsTxOut {
    pub value_sats: f64,
    pub script_pub_key: Vec<u8>,
}

#[derive(uniffi::Record)]
pub struct JsCreateRequest {
    pub outputs: Vec<JsTxOut>,
    pub fee_rate: f64,
    pub selected: Option<Vec<JsOutPoint>>,
    pub replaceable: bool,
}

#[derive(uniffi::Record)]
pub struct JsCreatedPsbt {
    pub psbt: Vec<u8>,
    pub fee: f64,
    pub vsize: f64,
    pub change_output_indexes: Vec<f64>,
    pub inputs: Vec<JsOutPoint>,
}

#[derive(uniffi::Record)]
pub struct JsSignedPsbt {
    pub psbt: Vec<u8>,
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
        updated_at: time(b.updated_at),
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
        script_pub_key: u.script_pub_key.0.clone(),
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
        first_seen_at: r.first_seen_at.map(time),
        confirmed_at: r.confirmed_at.map(time),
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
        script_pub_key: script.to_bytes(),
    }
}

pub fn created_psbt(c: &CreatedPsbt) -> JsCreatedPsbt {
    JsCreatedPsbt {
        psbt: c.psbt.serialize(),
        fee: c.fee as f64,
        vsize: c.vsize as f64,
        change_output_indexes: c.change_output_indexes.iter().map(|i| f64::from(*i)).collect(),
        inputs: outpoints(&c.inputs),
    }
}

pub fn signed_psbt(psbt: &bitcoin::Psbt, signed: &[u32]) -> JsSignedPsbt {
    JsSignedPsbt {
        psbt: psbt.serialize(),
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

pub fn from_outpoint(o: JsOutPoint) -> Result<bitcoin::OutPoint> {
    Ok(bitcoin::OutPoint {
        txid: txid(&o.txid)?,
        vout: u32_of(o.vout, "vout")?,
    })
}

pub fn from_outpoints(items: Vec<JsOutPoint>) -> Result<Vec<bitcoin::OutPoint>> {
    items.into_iter().map(from_outpoint).collect()
}

pub fn from_create_request(r: JsCreateRequest) -> Result<CreateRequest> {
    let outputs = r
        .outputs
        .into_iter()
        .map(|o| {
            Ok((
                bitcoin::ScriptBuf::from_bytes(o.script_pub_key),
                uint(o.value_sats, "valueSats")?,
            ))
        })
        .collect::<Result<_>>()?;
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
