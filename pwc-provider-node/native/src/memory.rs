//! `NativeMemory`: the in-memory wallet of the Rust library, its simulation controls and its backend methods.
//!
//! An unknown identifier given to a simulation control makes the Rust library panic; the panic is thrown as an
//! error and leaves the backend unusable, as in the Java SDK.

use std::collections::HashSet;
use std::sync::{Arc, RwLock};

use napi::bindgen_prelude::Uint8Array;
use napi_derive::napi;
use pwc_provider::backend::WalletBackend;
use pwc_provider::error::PwcError;
use pwc_provider::memory::MemoryBackend;
use pwc_provider::types::{Id, MessageFormat, Text};

use crate::convert::*;
use crate::records::*;

#[napi]
pub struct NativeMemory {
    memory: RwLock<Option<Arc<MemoryBackend>>>,
}

impl NativeMemory {
    pub fn get(&self) -> Result<Arc<MemoryBackend>> {
        self.memory.read().unwrap().clone().ok_or_else(closed)
    }
}

fn reserved(items: Vec<JsOutPoint>) -> Result<HashSet<bitcoin::OutPoint>> {
    Ok(from_outpoints(items)?.into_iter().collect())
}

fn checked<T>(r: std::result::Result<T, PwcError>) -> Result<T> {
    r.map_err(pwc)
}

#[napi]
impl NativeMemory {
    #[napi(factory)]
    pub fn demo() -> NativeMemory {
        NativeMemory {
            memory: RwLock::new(Some(Arc::new(MemoryBackend::demo()))),
        }
    }

    #[napi]
    pub fn close(&self) {
        self.memory.write().unwrap().take();
    }

    #[napi(catch_unwind)]
    pub fn add_wallet(&self, wallet_id: String, name: String, network: String, kind: String) -> Result<String> {
        let wallet: Id = parse(wallet_id)?;
        let name: Text = parse(name)?;
        let kind = wallet_kind(&kind)?;
        Ok(self
            .get()?
            .add_wallet(wallet.as_str(), name.as_str(), &network, kind)
            .to_string())
    }

    #[napi(catch_unwind)]
    pub fn add_account(
        &self,
        wallet_id: String,
        account_id: String,
        name: String,
        script_type: String,
        can_sign: bool,
    ) -> Result<String> {
        let wallet: Id = parse(wallet_id)?;
        let account: Id = parse(account_id)?;
        let name: Text = parse(name)?;
        let script_type = parse(script_type)?;
        Ok(self
            .get()?
            .add_account(&wallet, account.as_str(), name.as_str(), script_type, can_sign)
            .to_string())
    }

    #[napi(catch_unwind)]
    pub fn set_wallet_state(&self, wallet_id: String, state: String) -> Result<()> {
        let wallet: Id = parse(wallet_id)?;
        let state = wallet_state(&state)?;
        self.get()?.set_wallet_state(wallet.as_str(), state);
        Ok(())
    }

    #[napi(catch_unwind)]
    pub fn receive(&self, account_id: String, value: f64, confirmations: f64, coinbase: bool) -> Result<String> {
        let account: Id = parse(account_id)?;
        let value = uint(value, "value")?;
        let confirmations = u32_of(confirmations, "confirmations")?;
        let m = self.get()?;
        let txid = if coinbase {
            m.receive_coinbase(&account, value, confirmations)
        } else {
            m.receive(&account, value, confirmations)
        };
        Ok(txid.to_string())
    }

    #[napi(catch_unwind)]
    pub fn receive_conflicting(&self, account_id: String, conflicting: String, value: f64) -> Result<String> {
        let account: Id = parse(account_id)?;
        let conflicting = txid(&conflicting)?;
        let value = uint(value, "value")?;
        Ok(self
            .get()?
            .receive_conflicting(&account, &conflicting, value)
            .to_string())
    }

    #[napi(catch_unwind)]
    pub fn replace(&self, network: String, replaced: String, by: String) -> Result<()> {
        let (replaced, by) = (txid(&replaced)?, txid(&by)?);
        self.get()?.replace(&network, &replaced, &by);
        Ok(())
    }

    #[napi(catch_unwind)]
    pub fn drop_pending(&self, network: String, pending: String) -> Result<()> {
        let pending = txid(&pending)?;
        self.get()?.drop_pending(&network, &pending);
        Ok(())
    }

    #[napi(catch_unwind)]
    pub fn mine(&self, network: String, blocks: f64) -> Result<()> {
        let blocks = u32_of(blocks, "blocks")?;
        self.get()?.mine(&network, blocks);
        Ok(())
    }

    #[napi(catch_unwind)]
    pub fn reorg(&self, network: String, depth: f64) -> Result<()> {
        let depth = u32_of(depth, "depth")?;
        self.get()?.reorg(&network, depth);
        Ok(())
    }

    #[napi(catch_unwind)]
    pub fn set_offline(&self, network: String, offline: bool) -> Result<()> {
        self.get()?.set_offline(&network, offline);
        Ok(())
    }

    #[napi(catch_unwind)]
    pub fn set_fee_estimate(&self, network: String, sat_per_kvb: Option<f64>) -> Result<()> {
        let rate = sat_per_kvb.map(|r| uint(r, "satPerKvb")).transpose()?;
        self.get()?.set_fee_estimate(&network, rate);
        Ok(())
    }

    #[napi(catch_unwind)]
    pub fn spend_by_user(&self, account_id: String, outpoint: JsOutPoint, value: f64) -> Result<String> {
        let account: Id = parse(account_id)?;
        let outpoint = from_outpoint(outpoint)?;
        let value = uint(value, "value")?;
        Ok(self.get()?.spend_by_user(&account, &outpoint, value).to_string())
    }

    #[napi(catch_unwind)]
    pub fn tip(&self, network: String) -> Result<u32> {
        Ok(self.get()?.tip(&network))
    }

    // -----------------------------------------------------------------------------------------------------
    // WalletBackend

    #[napi]
    pub fn wallets(&self) -> Result<Vec<JsWalletInfo>> {
        Ok(self.get()?.wallets().iter().map(wallet_info).collect())
    }

    #[napi]
    pub fn wallet(&self, wallet_id: String) -> Result<Option<JsWalletInfo>> {
        Ok(self.get()?.wallet(&wallet_id).as_ref().map(wallet_info))
    }

    #[napi]
    pub fn account(&self, account_id: String) -> Result<Option<JsAccountInfo>> {
        Ok(self.get()?.account(&account_id).as_ref().map(account_info))
    }

    #[napi]
    pub fn balance(&self, account_id: String, reserved_outpoints: Vec<JsOutPoint>) -> Result<JsBalance> {
        let r = reserved(reserved_outpoints)?;
        Ok(balance(&checked(self.get()?.balance(&account_id, &r))?))
    }

    #[napi]
    pub fn receive_address(&self, account_id: String) -> Result<JsAddressRecord> {
        Ok(address_record(&checked(self.get()?.receive_address(&account_id))?))
    }

    #[napi]
    pub fn create_address(&self, account_id: String, label: Option<String>) -> Result<JsAddressRecord> {
        let label: Option<Text> = label.map(parse).transpose()?;
        Ok(address_record(&checked(
            self.get()?.create_address(&account_id, label.as_ref()),
        )?))
    }

    #[napi]
    pub fn addresses(&self, account_id: String) -> Result<Vec<JsAddressRecord>> {
        Ok(self.get()?.addresses(&account_id).iter().map(address_record).collect())
    }

    #[napi]
    pub fn utxos(&self, account_id: String, reserved_outpoints: Vec<JsOutPoint>) -> Result<Vec<JsUtxo>> {
        let r = reserved(reserved_outpoints)?;
        Ok(checked(self.get()?.utxos(&account_id, &r))?.iter().map(utxo).collect())
    }

    #[napi]
    pub fn transactions(&self, account_id: String) -> Result<Vec<JsTransactionRecord>> {
        Ok(checked(self.get()?.transactions(&account_id))?
            .iter()
            .map(transaction_record)
            .collect())
    }

    #[napi]
    pub fn owns_script(&self, account_id: String, script_pub_key: Uint8Array) -> Result<bool> {
        let script = bitcoin::ScriptBuf::from_bytes(script_pub_key.to_vec());
        Ok(self.get()?.owns_script(&account_id, &script))
    }

    #[napi]
    pub fn is_unspent(&self, account_id: String, outpoint: JsOutPoint) -> Result<bool> {
        let o = from_outpoint(outpoint)?;
        Ok(self.get()?.is_unspent(&account_id, &o))
    }

    #[napi]
    pub fn fee_estimate(&self, network: String, target_blocks: f64) -> Result<Option<f64>> {
        let blocks = uint(target_blocks, "targetBlocks")?;
        Ok(self.get()?.fee_estimate(&network, blocks).map(|f| f as f64))
    }

    #[napi]
    pub fn create_psbt(
        &self,
        account_id: String,
        request: JsCreateRequest,
        excluded: Vec<JsOutPoint>,
    ) -> Result<JsCreatedPsbt> {
        let request = from_create_request(request)?;
        let excluded = reserved(excluded)?;
        Ok(created_psbt(&checked(self.get()?.create_psbt(
            &account_id,
            &request,
            &excluded,
        ))?))
    }

    #[napi]
    pub fn owned_output(&self, account_id: String, outpoint: JsOutPoint) -> Result<Option<JsTxOut>> {
        let o = from_outpoint(outpoint)?;
        Ok(self
            .get()?
            .owned_output(&account_id, &o)
            .map(|t| txout(t.value.to_sat(), &t.script_pubkey)))
    }

    #[napi]
    pub fn sign_psbt(&self, account_id: String, psbt_bytes: Uint8Array, inputs: Vec<f64>) -> Result<JsSignedPsbt> {
        let mut p = psbt(&psbt_bytes)?;
        let inputs: Vec<usize> = indexes(inputs, "inputs")?.into_iter().map(|i| i as usize).collect();
        let signed = checked(self.get()?.sign_psbt(&account_id, &mut p, &inputs))?;
        Ok(signed_psbt(&p, &signed))
    }

    #[napi]
    pub fn sign_message(
        &self,
        account_id: String,
        script_pub_key: Uint8Array,
        message: String,
        format: String,
    ) -> Result<Uint8Array> {
        let script = bitcoin::ScriptBuf::from_bytes(script_pub_key.to_vec());
        let format: MessageFormat = parse(format)?;
        Ok(checked(self.get()?.sign_message(&account_id, &script, &message, format))?.into())
    }

    #[napi]
    pub fn broadcast(&self, network: String, transaction: Uint8Array) -> Result<String> {
        let tx: bitcoin::Transaction =
            bitcoin::consensus::deserialize(&transaction).map_err(|e| invalid(format!("invalid transaction: {e}")))?;
        Ok(checked(self.get()?.broadcast(&network, &tx))?.to_string())
    }
}
