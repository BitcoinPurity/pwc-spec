//! `JsBackend`: the Rust `WalletBackend` trait over a JavaScript wallet backend.
//!
//! The Provider calls the backend on its own threads. Each call goes to the main JavaScript thread through a
//! thread-safe function, as a `BackendCall` and a `BackendReply`; the calling thread waits for the reply. A reply
//! that is garbage-collected unanswered fails the call.

use std::sync::{mpsc, Mutex};

use napi::bindgen_prelude::{FnArgs, Uint8Array};
use napi::threadsafe_function::{ThreadsafeFunction, ThreadsafeFunctionCallMode};
use napi::Status;
use napi_derive::napi;
use pwc_provider::backend::{
    AccountInfo, AddressRecord, Balance, CreateRequest, CreatedPsbt, Reserved, TransactionRecord, Utxo, WalletBackend,
    WalletInfo,
};
use pwc_provider::error::{err, ErrorCode, PwcError};
use pwc_provider::types::{MessageFormat, Text};

use crate::convert::*;
use crate::records::*;

/// The arguments of a backend method; those the method does not take are null.
#[napi(object, use_nullable = true)]
#[derive(Default)]
pub struct BackendCall {
    pub method: String,
    pub account_id: Option<String>,
    pub wallet_id: Option<String>,
    pub network: Option<String>,
    pub reserved: Option<Vec<JsOutPoint>>,
    pub label: Option<String>,
    pub script_pub_key: Option<Uint8Array>,
    pub outpoint: Option<JsOutPoint>,
    pub target_blocks: Option<f64>,
    pub request: Option<JsCreateRequest>,
    pub psbt: Option<Uint8Array>,
    pub inputs: Option<Vec<f64>>,
    pub message: Option<String>,
    pub format: Option<String>,
    pub transaction: Option<Uint8Array>,
}

pub type Dispatcher = ThreadsafeFunction<
    FnArgs<(BackendCall, BackendReply)>,
    (),
    FnArgs<(BackendCall, BackendReply)>,
    Status,
    false,
    true,
>;

/// What the JavaScript backend answered.
enum Answer {
    Wallets(Vec<WalletInfo>),
    Wallet(Option<WalletInfo>),
    Account(Option<AccountInfo>),
    Balance(Balance),
    Address(AddressRecord),
    Addresses(Vec<AddressRecord>),
    Utxos(Vec<Utxo>),
    Transactions(Vec<TransactionRecord>),
    Bool(bool),
    Fee(Option<u64>),
    Created(CreatedPsbt),
    Owned(Option<bitcoin::TxOut>),
    Signed(bitcoin::Psbt, Vec<u32>),
    Bytes(Vec<u8>),
    Txid(bitcoin::Txid),
    Error(PwcError),
}

/// Why a call into the JavaScript backend gave no value.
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

/// The answer to one backend call. Each method converts and checks the value; an invalid value throws, and the
/// caller then calls `fail`.
#[napi]
pub struct BackendReply {
    tx: Mutex<Option<mpsc::Sender<Answer>>>,
}

impl BackendReply {
    fn send(&self, answer: Answer) {
        if let Some(tx) = self.tx.lock().unwrap().take() {
            let _ = tx.send(answer);
        }
    }
}

#[napi]
impl BackendReply {
    #[napi]
    pub fn wallets(&self, v: Vec<JsWalletInfo>) -> Result<()> {
        let v = v.into_iter().map(from_wallet_info).collect::<Result<_>>()?;
        self.send(Answer::Wallets(v));
        Ok(())
    }

    #[napi]
    pub fn wallet(&self, v: Option<JsWalletInfo>) -> Result<()> {
        self.send(Answer::Wallet(v.map(from_wallet_info).transpose()?));
        Ok(())
    }

    #[napi]
    pub fn account(&self, v: Option<JsAccountInfo>) -> Result<()> {
        self.send(Answer::Account(v.map(from_account_info).transpose()?));
        Ok(())
    }

    #[napi]
    pub fn balance(&self, v: JsBalance) -> Result<()> {
        self.send(Answer::Balance(from_balance(v)?));
        Ok(())
    }

    #[napi]
    pub fn receive_address(&self, v: JsAddressRecord) -> Result<()> {
        self.send(Answer::Address(from_address_record(v)?));
        Ok(())
    }

    #[napi]
    pub fn create_address(&self, v: JsAddressRecord) -> Result<()> {
        self.receive_address(v)
    }

    #[napi]
    pub fn addresses(&self, v: Vec<JsAddressRecord>) -> Result<()> {
        let v = v.into_iter().map(from_address_record).collect::<Result<_>>()?;
        self.send(Answer::Addresses(v));
        Ok(())
    }

    #[napi]
    pub fn utxos(&self, v: Vec<JsUtxo>) -> Result<()> {
        let v = v.into_iter().map(from_utxo).collect::<Result<_>>()?;
        self.send(Answer::Utxos(v));
        Ok(())
    }

    #[napi]
    pub fn transactions(&self, v: Vec<JsTransactionRecord>) -> Result<()> {
        let v = v.into_iter().map(from_transaction_record).collect::<Result<_>>()?;
        self.send(Answer::Transactions(v));
        Ok(())
    }

    #[napi]
    pub fn owns_script(&self, v: bool) {
        self.send(Answer::Bool(v));
    }

    #[napi]
    pub fn is_unspent(&self, v: bool) {
        self.send(Answer::Bool(v));
    }

    #[napi]
    pub fn fee_estimate(&self, v: Option<f64>) -> Result<()> {
        self.send(Answer::Fee(v.map(|v| uint(v, "the fee estimate")).transpose()?));
        Ok(())
    }

    #[napi]
    pub fn create_psbt(&self, v: JsCreatedPsbt) -> Result<()> {
        self.send(Answer::Created(from_created_psbt(v)?));
        Ok(())
    }

    #[napi]
    pub fn owned_output(&self, v: Option<JsTxOut>) -> Result<()> {
        self.send(Answer::Owned(v.map(from_txout).transpose()?));
        Ok(())
    }

    #[napi]
    pub fn sign_psbt(&self, v: JsSignedPsbt) -> Result<()> {
        let (psbt, signed) = from_signed_psbt(v)?;
        self.send(Answer::Signed(psbt, signed));
        Ok(())
    }

    #[napi]
    pub fn sign_message(&self, v: Uint8Array) {
        self.send(Answer::Bytes(v.to_vec()));
    }

    #[napi]
    pub fn broadcast(&self, v: String) -> Result<()> {
        self.send(Answer::Txid(txid(&v)?));
        Ok(())
    }

    /// The backend threw a `PwcError`; `details` is JSON text.
    #[napi]
    pub fn error(&self, code: String, message: String, details: Option<String>, retryable: Option<bool>) -> Result<()> {
        let details = details.map(|d| serde_json::from_str(&d)).transpose().map_err(invalid)?;
        self.send(Answer::Error(PwcError {
            code: parse(code)?,
            message,
            details,
            retryable,
        }));
        Ok(())
    }

    /// The backend failed otherwise, or gave an invalid value.
    #[napi]
    pub fn fail(&self) {
        self.tx.lock().unwrap().take();
    }
}

pub struct JsBackend {
    dispatcher: Dispatcher,
}

impl JsBackend {
    pub fn new(dispatcher: Dispatcher) -> JsBackend {
        JsBackend { dispatcher }
    }

    /// Calls the JavaScript backend and waits for its answer.
    fn call(&self, call: BackendCall) -> std::result::Result<Answer, Failure> {
        let (tx, rx) = mpsc::channel();
        let reply = BackendReply {
            tx: Mutex::new(Some(tx)),
        };
        let status = self
            .dispatcher
            .call(FnArgs::from((call, reply)), ThreadsafeFunctionCallMode::NonBlocking);
        if status != Status::Ok {
            return Err(Failure::Other);
        }
        match rx.recv() {
            Ok(Answer::Error(e)) => Err(Failure::Pwc(e)),
            Ok(a) => Ok(a),
            Err(_) => Err(Failure::Other),
        }
    }
}

fn call(method: &str) -> BackendCall {
    BackendCall {
        method: method.into(),
        ..BackendCall::default()
    }
}

fn account(method: &str, account_id: &str) -> BackendCall {
    BackendCall {
        account_id: Some(account_id.into()),
        ..call(method)
    }
}

fn reserved(r: &Reserved) -> Option<Vec<JsOutPoint>> {
    Some(outpoints(r))
}

impl WalletBackend for JsBackend {
    fn wallets(&self) -> Vec<WalletInfo> {
        match self.call(call("wallets")) {
            Ok(Answer::Wallets(v)) => v,
            _ => Vec::new(),
        }
    }

    fn wallet(&self, wallet_id: &str) -> Option<WalletInfo> {
        let c = BackendCall {
            wallet_id: Some(wallet_id.into()),
            ..call("wallet")
        };
        match self.call(c) {
            Ok(Answer::Wallet(v)) => v,
            _ => None,
        }
    }

    fn account(&self, account_id: &str) -> Option<AccountInfo> {
        match self.call(account("account", account_id)) {
            Ok(Answer::Account(v)) => v,
            _ => None,
        }
    }

    fn balance(&self, account_id: &str, r: &Reserved) -> std::result::Result<Balance, PwcError> {
        let c = BackendCall {
            reserved: reserved(r),
            ..account("balance", account_id)
        };
        match self.call(c) {
            Ok(Answer::Balance(v)) => Ok(v),
            Ok(_) => Err(Failure::Other.into()),
            Err(f) => Err(f.into()),
        }
    }

    fn receive_address(&self, account_id: &str) -> std::result::Result<AddressRecord, PwcError> {
        match self.call(account("receiveAddress", account_id)) {
            Ok(Answer::Address(v)) => Ok(v),
            Ok(_) => Err(Failure::Other.into()),
            Err(f) => Err(f.into()),
        }
    }

    fn create_address(&self, account_id: &str, label: Option<&Text>) -> std::result::Result<AddressRecord, PwcError> {
        let c = BackendCall {
            label: label.map(|l| l.to_string()),
            ..account("createAddress", account_id)
        };
        match self.call(c) {
            Ok(Answer::Address(v)) => Ok(v),
            Ok(_) => Err(Failure::Other.into()),
            Err(f) => Err(f.into()),
        }
    }

    fn addresses(&self, account_id: &str) -> Vec<AddressRecord> {
        match self.call(account("addresses", account_id)) {
            Ok(Answer::Addresses(v)) => v,
            _ => Vec::new(),
        }
    }

    fn utxos(&self, account_id: &str, r: &Reserved) -> std::result::Result<Vec<Utxo>, PwcError> {
        let c = BackendCall {
            reserved: reserved(r),
            ..account("utxos", account_id)
        };
        match self.call(c) {
            Ok(Answer::Utxos(v)) => Ok(v),
            Ok(_) => Err(Failure::Other.into()),
            Err(f) => Err(f.into()),
        }
    }

    fn transactions(&self, account_id: &str) -> std::result::Result<Vec<TransactionRecord>, PwcError> {
        match self.call(account("transactions", account_id)) {
            Ok(Answer::Transactions(v)) => Ok(v),
            Ok(_) => Err(Failure::Other.into()),
            Err(f) => Err(f.into()),
        }
    }

    fn owns_script(&self, account_id: &str, script: &bitcoin::Script) -> bool {
        let c = BackendCall {
            script_pub_key: Some(script.to_bytes().into()),
            ..account("ownsScript", account_id)
        };
        matches!(self.call(c), Ok(Answer::Bool(true)))
    }

    fn is_unspent(&self, account_id: &str, o: &bitcoin::OutPoint) -> bool {
        let c = BackendCall {
            outpoint: Some(outpoint(o)),
            ..account("isUnspent", account_id)
        };
        matches!(self.call(c), Ok(Answer::Bool(true)))
    }

    fn fee_estimate(&self, network: &str, target_blocks: u64) -> Option<u64> {
        let c = BackendCall {
            network: Some(network.into()),
            target_blocks: Some(target_blocks as f64),
            ..call("feeEstimate")
        };
        match self.call(c) {
            Ok(Answer::Fee(v)) => v,
            _ => None,
        }
    }

    fn create_psbt(
        &self,
        account_id: &str,
        request: &CreateRequest,
        excluded: &Reserved,
    ) -> std::result::Result<CreatedPsbt, PwcError> {
        let c = BackendCall {
            request: Some(create_request(request)),
            reserved: reserved(excluded),
            ..account("createPsbt", account_id)
        };
        match self.call(c) {
            Ok(Answer::Created(v)) => Ok(v),
            Ok(_) => Err(Failure::Other.into()),
            Err(f) => Err(f.into()),
        }
    }

    fn owned_output(&self, account_id: &str, o: &bitcoin::OutPoint) -> Option<bitcoin::TxOut> {
        let c = BackendCall {
            outpoint: Some(outpoint(o)),
            ..account("ownedOutput", account_id)
        };
        match self.call(c) {
            Ok(Answer::Owned(v)) => v,
            _ => None,
        }
    }

    fn sign_psbt(
        &self,
        account_id: &str,
        psbt: &mut bitcoin::Psbt,
        inputs: &[usize],
    ) -> std::result::Result<Vec<u32>, PwcError> {
        let c = BackendCall {
            psbt: Some(psbt.serialize().into()),
            inputs: Some(inputs.iter().map(|i| *i as f64).collect()),
            ..account("signPsbt", account_id)
        };
        match self.call(c) {
            Ok(Answer::Signed(signed, indexes)) => {
                *psbt = signed;
                Ok(indexes)
            }
            Ok(_) => Err(Failure::Other.into()),
            Err(f) => Err(f.into()),
        }
    }

    fn sign_message(
        &self,
        account_id: &str,
        script: &bitcoin::Script,
        message: &str,
        format: MessageFormat,
    ) -> std::result::Result<Vec<u8>, PwcError> {
        let c = BackendCall {
            script_pub_key: Some(script.to_bytes().into()),
            message: Some(message.into()),
            format: Some(name(&format)),
            ..account("signMessage", account_id)
        };
        match self.call(c) {
            Ok(Answer::Bytes(v)) => Ok(v),
            Ok(_) => Err(Failure::Other.into()),
            Err(f) => Err(f.into()),
        }
    }

    fn broadcast(&self, network: &str, tx: &bitcoin::Transaction) -> std::result::Result<bitcoin::Txid, PwcError> {
        let c = BackendCall {
            network: Some(network.into()),
            transaction: Some(bitcoin::consensus::serialize(tx).into()),
            ..call("broadcast")
        };
        match self.call(c) {
            Ok(Answer::Txid(v)) => Ok(v),
            Ok(_) => Err(Failure::Other.into()),
            Err(f) => Err(f.into()),
        }
    }
}
