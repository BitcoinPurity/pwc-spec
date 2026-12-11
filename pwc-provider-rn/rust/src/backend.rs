//! `ForeignBackend`, the wallet backend that TypeScript implements, and `HostBackend`, the Rust `WalletBackend`
//! over it.
//!
//! The Provider calls the backend from its own threads, never from the JavaScript thread. `HostBackend` blocks the
//! calling thread on each foreign call, which the JavaScript thread completes; the host's calls into the Provider do
//! not wait for the backend, so a backend that answers on the JavaScript thread cannot deadlock it.

use std::future::Future;
use std::sync::Arc;

use futures::executor::block_on;
use pwc_provider::backend::{
    AccountInfo, AddressRecord, Balance, CreateRequest, CreatedPsbt, Reserved, TransactionRecord, Utxo, WalletBackend,
    WalletInfo,
};
use pwc_provider::error::{err, ErrorCode, PwcError};
use pwc_provider::types::{MessageFormat, Text};

use crate::convert::*;
use crate::error::{invalid, NativeError, Result};
use crate::records::*;

/// The methods of the Rust `WalletBackend`. A method fails with `NativeError::Pwc` for a `PwcError` of the host,
/// and with `NativeError::Failed` for any other exception, which TypeScript has printed.
#[uniffi::export(with_foreign)]
#[async_trait::async_trait]
pub trait ForeignBackend: Send + Sync {
    async fn wallets(&self) -> Result<Vec<JsWalletInfo>>;
    async fn wallet(&self, wallet_id: String) -> Result<Option<JsWalletInfo>>;
    async fn account(&self, account_id: String) -> Result<Option<JsAccountInfo>>;
    async fn balance(&self, account_id: String, reserved: Vec<JsOutPoint>) -> Result<JsBalance>;
    async fn receive_address(&self, account_id: String) -> Result<JsAddressRecord>;
    async fn create_address(&self, account_id: String, label: Option<String>) -> Result<JsAddressRecord>;
    async fn addresses(&self, account_id: String) -> Result<Vec<JsAddressRecord>>;
    async fn utxos(&self, account_id: String, reserved: Vec<JsOutPoint>) -> Result<Vec<JsUtxo>>;
    async fn transactions(&self, account_id: String) -> Result<Vec<JsTransactionRecord>>;
    async fn owns_script(&self, account_id: String, script_pub_key: Vec<u8>) -> Result<bool>;
    async fn is_unspent(&self, account_id: String, outpoint: JsOutPoint) -> Result<bool>;
    async fn fee_estimate(&self, network: String, target_blocks: f64) -> Result<Option<f64>>;
    async fn create_psbt(
        &self,
        account_id: String,
        request: JsCreateRequest,
        excluded: Vec<JsOutPoint>,
    ) -> Result<JsCreatedPsbt>;
    async fn owned_output(&self, account_id: String, outpoint: JsOutPoint) -> Result<Option<JsTxOut>>;
    async fn sign_psbt(&self, account_id: String, psbt: Vec<u8>, inputs: Vec<f64>) -> Result<JsSignedPsbt>;
    async fn sign_message(
        &self,
        account_id: String,
        script_pub_key: Vec<u8>,
        message: String,
        format: String,
    ) -> Result<Vec<u8>>;
    async fn broadcast(&self, network: String, transaction: Vec<u8>) -> Result<String>;
    /// Prints that `method` gave an invalid value.
    async fn report(&self, method: String, message: String);
}

/// Why a call gave no value.
enum Failure {
    Pwc(PwcError),
    Other,
}

impl From<Failure> for PwcError {
    fn from(f: Failure) -> PwcError {
        match f {
            Failure::Pwc(e) => e,
            Failure::Other => err(ErrorCode::InternalError, "The wallet backend failed"),
        }
    }
}

pub struct HostBackend {
    foreign: Arc<dyn ForeignBackend>,
}

impl HostBackend {
    pub fn new(foreign: Arc<dyn ForeignBackend>) -> HostBackend {
        HostBackend { foreign }
    }

    /// Waits for a foreign call and checks its value; an invalid value is reported.
    fn call<J, T>(
        &self,
        method: &str,
        call: impl Future<Output = Result<J>>,
        check: impl FnOnce(J) -> Result<T>,
    ) -> std::result::Result<T, Failure> {
        let report = |e: NativeError| {
            block_on(self.foreign.report(method.into(), e.to_string()));
            Failure::Other
        };
        match block_on(call) {
            Ok(v) => check(v).map_err(report),
            Err(NativeError::Pwc {
                code,
                message,
                details,
                retryable,
            }) => {
                let e = || -> Result<PwcError> {
                    Ok(PwcError {
                        code: parse(code)?,
                        message,
                        details: details.map(|d| serde_json::from_str(&d)).transpose().map_err(invalid)?,
                        retryable,
                    })
                };
                Err(e().map_or_else(report, Failure::Pwc))
            }
            Err(e @ NativeError::Invalid { .. }) => Err(report(e)),
            Err(_) => Err(Failure::Other),
        }
    }
}

fn all<J, T>(items: Vec<J>, f: impl Fn(J) -> Result<T>) -> Result<Vec<T>> {
    items.into_iter().map(f).collect()
}

impl WalletBackend for HostBackend {
    fn wallets(&self) -> Vec<WalletInfo> {
        let f = self.foreign.wallets();
        self.call("wallets", f, |v| all(v, from_wallet_info))
            .unwrap_or_default()
    }

    fn wallet(&self, wallet_id: &str) -> Option<WalletInfo> {
        let f = self.foreign.wallet(wallet_id.into());
        self.call("wallet", f, |v| v.map(from_wallet_info).transpose())
            .unwrap_or_default()
    }

    fn account(&self, account_id: &str) -> Option<AccountInfo> {
        let f = self.foreign.account(account_id.into());
        self.call("account", f, |v| v.map(from_account_info).transpose())
            .unwrap_or_default()
    }

    fn balance(&self, account_id: &str, r: &Reserved) -> std::result::Result<Balance, PwcError> {
        let f = self.foreign.balance(account_id.into(), outpoints(r));
        Ok(self.call("balance", f, from_balance)?)
    }

    fn receive_address(&self, account_id: &str) -> std::result::Result<AddressRecord, PwcError> {
        let f = self.foreign.receive_address(account_id.into());
        Ok(self.call("receiveAddress", f, from_address_record)?)
    }

    fn create_address(&self, account_id: &str, label: Option<&Text>) -> std::result::Result<AddressRecord, PwcError> {
        let f = self
            .foreign
            .create_address(account_id.into(), label.map(|l| l.to_string()));
        Ok(self.call("createAddress", f, from_address_record)?)
    }

    fn addresses(&self, account_id: &str) -> Vec<AddressRecord> {
        let f = self.foreign.addresses(account_id.into());
        self.call("addresses", f, |v| all(v, from_address_record))
            .unwrap_or_default()
    }

    fn utxos(&self, account_id: &str, r: &Reserved) -> std::result::Result<Vec<Utxo>, PwcError> {
        let f = self.foreign.utxos(account_id.into(), outpoints(r));
        Ok(self.call("utxos", f, |v| all(v, from_utxo))?)
    }

    fn transactions(&self, account_id: &str) -> std::result::Result<Vec<TransactionRecord>, PwcError> {
        let f = self.foreign.transactions(account_id.into());
        Ok(self.call("transactions", f, |v| all(v, from_transaction_record))?)
    }

    fn owns_script(&self, account_id: &str, script: &bitcoin::Script) -> bool {
        let f = self.foreign.owns_script(account_id.into(), script.to_bytes());
        self.call("ownsScript", f, Ok).unwrap_or(false)
    }

    fn is_unspent(&self, account_id: &str, o: &bitcoin::OutPoint) -> bool {
        let f = self.foreign.is_unspent(account_id.into(), outpoint(o));
        self.call("isUnspent", f, Ok).unwrap_or(false)
    }

    fn fee_estimate(&self, network: &str, target_blocks: u64) -> Option<u64> {
        let f = self.foreign.fee_estimate(network.into(), target_blocks as f64);
        self.call("feeEstimate", f, |v| v.map(|v| uint(v, "the fee estimate")).transpose())
            .unwrap_or_default()
    }

    fn create_psbt(
        &self,
        account_id: &str,
        request: &CreateRequest,
        excluded: &Reserved,
    ) -> std::result::Result<CreatedPsbt, PwcError> {
        let f = self
            .foreign
            .create_psbt(account_id.into(), create_request(request), outpoints(excluded));
        Ok(self.call("createPsbt", f, from_created_psbt)?)
    }

    fn owned_output(&self, account_id: &str, o: &bitcoin::OutPoint) -> Option<bitcoin::TxOut> {
        let f = self.foreign.owned_output(account_id.into(), outpoint(o));
        self.call("ownedOutput", f, |v| v.map(from_txout).transpose())
            .unwrap_or_default()
    }

    fn sign_psbt(
        &self,
        account_id: &str,
        psbt: &mut bitcoin::Psbt,
        inputs: &[usize],
    ) -> std::result::Result<Vec<u32>, PwcError> {
        let f = self.foreign.sign_psbt(
            account_id.into(),
            psbt.serialize(),
            inputs.iter().map(|i| *i as f64).collect(),
        );
        let (signed, indexes) = self.call("signPsbt", f, from_signed_psbt)?;
        *psbt = signed;
        Ok(indexes)
    }

    fn sign_message(
        &self,
        account_id: &str,
        script: &bitcoin::Script,
        message: &str,
        format: MessageFormat,
    ) -> std::result::Result<Vec<u8>, PwcError> {
        let f = self
            .foreign
            .sign_message(account_id.into(), script.to_bytes(), message.into(), name(&format));
        Ok(self.call("signMessage", f, Ok)?)
    }

    fn broadcast(&self, network: &str, tx: &bitcoin::Transaction) -> std::result::Result<bitcoin::Txid, PwcError> {
        let f = self
            .foreign
            .broadcast(network.into(), bitcoin::consensus::serialize(tx));
        Ok(self.call("broadcast", f, |v| txid(&v))?)
    }
}
