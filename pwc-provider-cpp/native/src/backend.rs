//! `CBackend`: the Rust `WalletBackend` trait over a `pwc_backend` table of C callbacks, and the `pwc_result`
//! the callbacks answer into.

#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_void};
use std::sync::atomic::{AtomicBool, Ordering};

use pwc_provider::backend::{
    AccountInfo, AddressRecord, Balance, CreateRequest, CreatedPsbt, Reserved, TransactionRecord, Utxo, WalletBackend,
    WalletInfo,
};
use pwc_provider::error::{err, ErrorCode, PwcError};
use pwc_provider::types::{MessageFormat, Text};
use serde_json::Value;

use crate::convert::*;
use crate::ffi::*;
use crate::records::*;
use crate::{call, Error, Result};

/// What a callback answers with.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Wallets,
    Wallet,
    Account,
    Balance,
    Address,
    Addresses,
    Utxos,
    Transactions,
    Bool,
    U64,
    CreatedPsbt,
    TxOut,
    SignedPsbt,
    Bytes,
    Txid,
}

enum Outcome {
    Error(PwcError),
    Wallets(Vec<WalletInfo>),
    Wallet(WalletInfo),
    Account(AccountInfo),
    Balance(Balance),
    Address(AddressRecord),
    Addresses(Vec<AddressRecord>),
    Utxos(Vec<Utxo>),
    Transactions(Vec<TransactionRecord>),
    Bool(bool),
    U64(u64),
    CreatedPsbt(CreatedPsbt),
    TxOut(bitcoin::TxOut),
    SignedPsbt(bitcoin::Psbt, Vec<u32>),
    Bytes(Vec<u8>),
    Txid(bitcoin::Txid),
}

pub struct pwc_result {
    method: &'static str,
    kind: Kind,
    outcome: Option<Outcome>,
}

/// Puts the result `f` builds into `out`, if `out` expects a result of `kind`; a refused result is printed.
unsafe fn set(out: *mut pwc_result, kind: Option<Kind>, f: impl FnOnce() -> Result<Outcome>) -> pwc_status {
    call(|| {
        let out = out_arg(out, "out")?;
        let made = match kind {
            Some(k) if k != out.kind => Err(invalid(format!(
                "a {k:?} result where a {:?} result is expected",
                out.kind
            ))),
            _ => f(),
        };
        match made {
            Ok(o) => {
                out.outcome = Some(o);
                Ok(())
            }
            Err(e) => {
                eprintln!(
                    "pwc-provider: the wallet backend's {} returned an invalid value: {e:?}",
                    out.method
                );
                Err(e)
            }
        }
    })
}

unsafe fn items<C, T>(p: *const C, len: usize, f: unsafe fn(&C) -> Result<T>) -> Result<Vec<T>> {
    slice_arg(p, len, "items")?.iter().map(|i| f(i)).collect()
}

#[no_mangle]
pub unsafe extern "C" fn pwc_result_error(
    out: *mut pwc_result,
    code: i32,
    message: *const c_char,
    details: *const c_char,
    has_retryable: bool,
    retryable: bool,
) -> pwc_status {
    set(out, None, || {
        let message = str_arg(message, "message")?;
        if message.is_empty() {
            return Err(invalid("message is empty"));
        }
        let details = opt_str_arg(details, "details")?
            .map(serde_json::from_str::<Value>)
            .transpose()
            .map_err(invalid)?;
        Ok(Outcome::Error(PwcError {
            code: enum_arg(code, &ErrorCode::ALL, "code")?,
            message: message.to_string(),
            details,
            retryable: has_retryable.then_some(retryable),
        }))
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_result_wallets(out: *mut pwc_result, p: *const pwc_wallet_info, len: usize) -> pwc_status {
    set(out, Some(Kind::Wallets), || {
        items(p, len, from_wallet_info).map(Outcome::Wallets)
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_result_wallet(out: *mut pwc_result, w: *const pwc_wallet_info) -> pwc_status {
    set(out, Some(Kind::Wallet), || {
        from_wallet_info(ref_arg(w, "wallet")?).map(Outcome::Wallet)
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_result_account(out: *mut pwc_result, a: *const pwc_account_info) -> pwc_status {
    set(out, Some(Kind::Account), || {
        from_account_info(ref_arg(a, "account")?).map(Outcome::Account)
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_result_balance(out: *mut pwc_result, b: *const pwc_balance) -> pwc_status {
    set(out, Some(Kind::Balance), || {
        from_balance(ref_arg(b, "balance")?).map(Outcome::Balance)
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_result_address(out: *mut pwc_result, a: *const pwc_address_record) -> pwc_status {
    set(out, Some(Kind::Address), || {
        from_address_record(ref_arg(a, "address")?).map(Outcome::Address)
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_result_addresses(
    out: *mut pwc_result,
    p: *const pwc_address_record,
    len: usize,
) -> pwc_status {
    set(out, Some(Kind::Addresses), || {
        items(p, len, from_address_record).map(Outcome::Addresses)
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_result_utxos(out: *mut pwc_result, p: *const pwc_utxo, len: usize) -> pwc_status {
    set(out, Some(Kind::Utxos), || items(p, len, from_utxo).map(Outcome::Utxos))
}

#[no_mangle]
pub unsafe extern "C" fn pwc_result_transactions(
    out: *mut pwc_result,
    p: *const pwc_transaction_record,
    len: usize,
) -> pwc_status {
    set(out, Some(Kind::Transactions), || {
        items(p, len, from_transaction_record).map(Outcome::Transactions)
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_result_bool(out: *mut pwc_result, value: bool) -> pwc_status {
    set(out, Some(Kind::Bool), || Ok(Outcome::Bool(value)))
}

#[no_mangle]
pub unsafe extern "C" fn pwc_result_u64(out: *mut pwc_result, value: u64) -> pwc_status {
    set(out, Some(Kind::U64), || Ok(Outcome::U64(value)))
}

#[no_mangle]
pub unsafe extern "C" fn pwc_result_created_psbt(out: *mut pwc_result, c: *const pwc_created_psbt) -> pwc_status {
    set(out, Some(Kind::CreatedPsbt), || {
        from_created_psbt(ref_arg(c, "created")?).map(Outcome::CreatedPsbt)
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_result_txout(out: *mut pwc_result, t: *const pwc_txout) -> pwc_status {
    set(out, Some(Kind::TxOut), || {
        from_txout(ref_arg(t, "txout")?).map(Outcome::TxOut)
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_result_signed_psbt(out: *mut pwc_result, s: *const pwc_signed_psbt) -> pwc_status {
    set(out, Some(Kind::SignedPsbt), || {
        let s = ref_arg(s, "signed_psbt")?;
        Ok(Outcome::SignedPsbt(
            psbt(bytes_arg(s.psbt, "psbt")?)?,
            u32s_arg(s.signed_inputs, "signed_inputs")?,
        ))
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_result_bytes(out: *mut pwc_result, data: *const u8, len: usize) -> pwc_status {
    set(out, Some(Kind::Bytes), || {
        Ok(Outcome::Bytes(slice_arg(data, len, "data")?.to_vec()))
    })
}

#[no_mangle]
pub unsafe extern "C" fn pwc_result_txid(out: *mut pwc_result, t: *const c_char) -> pwc_status {
    set(out, Some(Kind::Txid), || txid_arg(t, "txid").map(Outcome::Txid))
}

// ---------------------------------------------------------------------------------------------------------
// CBackend

pub struct CBackend {
    table: pwc_backend,
    /// Set once the Provider was created: from then on, dropping the backend calls `release`.
    armed: AtomicBool,
}

// SAFETY: the host promises that its callbacks may be called from any thread; the Provider never calls them
// concurrently.
unsafe impl Send for CBackend {}
unsafe impl Sync for CBackend {}

impl Drop for CBackend {
    fn drop(&mut self) {
        if let (true, Some(release)) = (self.armed.load(Ordering::Acquire), self.table.release) {
            // SAFETY: the host's release callback, called once.
            unsafe { release(self.table.ctx) };
        }
    }
}

fn failed() -> PwcError {
    err(ErrorCode::InternalError, "The wallet backend failed")
}

impl CBackend {
    /// Every callback but `wallet` and `release` is required.
    pub fn new(table: &pwc_backend) -> Result<CBackend> {
        let t = table;
        let required = [
            t.wallets.is_some(),
            t.account.is_some(),
            t.balance.is_some(),
            t.receive_address.is_some(),
            t.create_address.is_some(),
            t.addresses.is_some(),
            t.utxos.is_some(),
            t.transactions.is_some(),
            t.owns_script.is_some(),
            t.is_unspent.is_some(),
            t.fee_estimate.is_some(),
            t.create_psbt.is_some(),
            t.owned_output.is_some(),
            t.sign_psbt.is_some(),
            t.sign_message.is_some(),
            t.broadcast.is_some(),
        ];
        if required.contains(&false) {
            return Err(Error::Invalid("a required callback of the backend is NULL".into()));
        }
        Ok(CBackend {
            table: *table,
            armed: AtomicBool::new(false),
        })
    }

    pub fn arm(&self) {
        self.armed.store(true, Ordering::Release);
    }

    fn ctx(&self) -> *mut c_void {
        self.table.ctx
    }

    /// Calls a callback with a fresh `pwc_result` of `kind` and returns what it put there.
    fn call(&self, method: &'static str, kind: Kind, f: impl FnOnce(*mut pwc_result)) -> Option<Outcome> {
        let mut result = pwc_result {
            method,
            kind,
            outcome: None,
        };
        f(&mut result);
        result.outcome
    }
}

/// `Some(callback)`, for a callback `CBackend::new` checked.
macro_rules! cb {
    ($self:ident . $name:ident) => {
        $self.table.$name.expect("checked by CBackend::new")
    };
}

impl WalletBackend for CBackend {
    fn wallets(&self) -> Vec<WalletInfo> {
        match self.call("wallets", Kind::Wallets, |out| unsafe {
            cb!(self.wallets)(self.ctx(), out)
        }) {
            Some(Outcome::Wallets(w)) => w,
            _ => Vec::new(),
        }
    }

    fn wallet(&self, wallet_id: &str) -> Option<WalletInfo> {
        let Some(f) = self.table.wallet else {
            return self.wallets().into_iter().find(|w| w.wallet_id.as_str() == wallet_id);
        };
        let mut a = Arena::default();
        let id = a.str(wallet_id);
        match self.call("wallet", Kind::Wallet, |out| unsafe { f(self.ctx(), id, out) }) {
            Some(Outcome::Wallet(w)) => Some(w),
            _ => None,
        }
    }

    fn account(&self, account_id: &str) -> Option<AccountInfo> {
        let mut a = Arena::default();
        let id = a.str(account_id);
        match self.call("account", Kind::Account, |out| unsafe {
            cb!(self.account)(self.ctx(), id, out)
        }) {
            Some(Outcome::Account(i)) => Some(i),
            _ => None,
        }
    }

    fn balance(&self, account_id: &str, reserved: &Reserved) -> std::result::Result<Balance, PwcError> {
        let mut a = Arena::default();
        let (id, reserved) = (a.str(account_id), a.outpoints(reserved));
        match self.call("balance", Kind::Balance, |out| unsafe {
            cb!(self.balance)(self.ctx(), id, reserved, out)
        }) {
            Some(Outcome::Balance(b)) => Ok(b),
            Some(Outcome::Error(e)) => Err(e),
            _ => Err(failed()),
        }
    }

    fn receive_address(&self, account_id: &str) -> std::result::Result<AddressRecord, PwcError> {
        let mut a = Arena::default();
        let id = a.str(account_id);
        match self.call("receive_address", Kind::Address, |out| unsafe {
            cb!(self.receive_address)(self.ctx(), id, out)
        }) {
            Some(Outcome::Address(r)) => Ok(r),
            Some(Outcome::Error(e)) => Err(e),
            _ => Err(failed()),
        }
    }

    fn create_address(&self, account_id: &str, label: Option<&Text>) -> std::result::Result<AddressRecord, PwcError> {
        let mut a = Arena::default();
        let (id, label) = (a.str(account_id), a.opt_str(label.map(|l| l.as_str())));
        match self.call("create_address", Kind::Address, |out| unsafe {
            cb!(self.create_address)(self.ctx(), id, label, out)
        }) {
            Some(Outcome::Address(r)) => Ok(r),
            Some(Outcome::Error(e)) => Err(e),
            _ => Err(failed()),
        }
    }

    fn addresses(&self, account_id: &str) -> Vec<AddressRecord> {
        let mut a = Arena::default();
        let id = a.str(account_id);
        match self.call("addresses", Kind::Addresses, |out| unsafe {
            cb!(self.addresses)(self.ctx(), id, out)
        }) {
            Some(Outcome::Addresses(r)) => r,
            _ => Vec::new(),
        }
    }

    fn utxos(&self, account_id: &str, reserved: &Reserved) -> std::result::Result<Vec<Utxo>, PwcError> {
        let mut a = Arena::default();
        let (id, reserved) = (a.str(account_id), a.outpoints(reserved));
        match self.call("utxos", Kind::Utxos, |out| unsafe {
            cb!(self.utxos)(self.ctx(), id, reserved, out)
        }) {
            Some(Outcome::Utxos(u)) => Ok(u),
            Some(Outcome::Error(e)) => Err(e),
            _ => Err(failed()),
        }
    }

    fn transactions(&self, account_id: &str) -> std::result::Result<Vec<TransactionRecord>, PwcError> {
        let mut a = Arena::default();
        let id = a.str(account_id);
        match self.call("transactions", Kind::Transactions, |out| unsafe {
            cb!(self.transactions)(self.ctx(), id, out)
        }) {
            Some(Outcome::Transactions(t)) => Ok(t),
            Some(Outcome::Error(e)) => Err(e),
            _ => Err(failed()),
        }
    }

    fn owns_script(&self, account_id: &str, script: &bitcoin::Script) -> bool {
        let mut a = Arena::default();
        let (id, script) = (a.str(account_id), a.bytes(script.to_bytes()));
        matches!(
            self.call("owns_script", Kind::Bool, |out| unsafe {
                cb!(self.owns_script)(self.ctx(), id, script, out)
            }),
            Some(Outcome::Bool(true))
        )
    }

    fn is_unspent(&self, account_id: &str, outpoint: &bitcoin::OutPoint) -> bool {
        let mut a = Arena::default();
        let (id, o) = (a.str(account_id), a.outpoints([outpoint]));
        matches!(
            self.call("is_unspent", Kind::Bool, |out| unsafe {
                cb!(self.is_unspent)(self.ctx(), id, o.items, out)
            }),
            Some(Outcome::Bool(true))
        )
    }

    fn fee_estimate(&self, network: &str, target_blocks: u64) -> Option<u64> {
        let mut a = Arena::default();
        let n = a.str(network);
        match self.call("fee_estimate", Kind::U64, |out| unsafe {
            cb!(self.fee_estimate)(self.ctx(), n, target_blocks, out)
        }) {
            Some(Outcome::U64(v)) => Some(v),
            _ => None,
        }
    }

    fn create_psbt(
        &self,
        account_id: &str,
        request: &CreateRequest,
        excluded: &Reserved,
    ) -> std::result::Result<CreatedPsbt, PwcError> {
        let mut a = Arena::default();
        let id = a.str(account_id);
        let r = create_request(&mut a, request);
        let excluded = a.outpoints(excluded);
        match self.call("create_psbt", Kind::CreatedPsbt, |out| unsafe {
            cb!(self.create_psbt)(self.ctx(), id, &r, excluded, out)
        }) {
            Some(Outcome::CreatedPsbt(c)) => Ok(c),
            Some(Outcome::Error(e)) => Err(e),
            _ => Err(failed()),
        }
    }

    fn owned_output(&self, account_id: &str, outpoint: &bitcoin::OutPoint) -> Option<bitcoin::TxOut> {
        let mut a = Arena::default();
        let (id, o) = (a.str(account_id), a.outpoints([outpoint]));
        match self.call("owned_output", Kind::TxOut, |out| unsafe {
            cb!(self.owned_output)(self.ctx(), id, o.items, out)
        }) {
            Some(Outcome::TxOut(t)) => Some(t),
            _ => None,
        }
    }

    fn sign_psbt(
        &self,
        account_id: &str,
        psbt: &mut bitcoin::Psbt,
        inputs: &[usize],
    ) -> std::result::Result<Vec<u32>, PwcError> {
        let mut a = Arena::default();
        let id = a.str(account_id);
        let bytes = a.bytes(psbt.serialize());
        let inputs = a.u32s(inputs.iter().map(|i| *i as u32).collect());
        match self.call("sign_psbt", Kind::SignedPsbt, |out| unsafe {
            cb!(self.sign_psbt)(self.ctx(), id, bytes, inputs, out)
        }) {
            Some(Outcome::SignedPsbt(signed, indexes)) => {
                *psbt = signed;
                Ok(indexes)
            }
            Some(Outcome::Error(e)) => Err(e),
            _ => Err(failed()),
        }
    }

    fn sign_message(
        &self,
        account_id: &str,
        script: &bitcoin::Script,
        message: &str,
        format: MessageFormat,
    ) -> std::result::Result<Vec<u8>, PwcError> {
        let mut a = Arena::default();
        let (id, script) = (a.str(account_id), a.bytes(script.to_bytes()));
        let message = pwc_str {
            data: message.as_ptr().cast::<c_char>(),
            len: message.len(),
        };
        let format = enum_value(&format, &MESSAGE_FORMATS);
        match self.call("sign_message", Kind::Bytes, |out| unsafe {
            cb!(self.sign_message)(self.ctx(), id, script, message, format, out)
        }) {
            Some(Outcome::Bytes(b)) => Ok(b),
            Some(Outcome::Error(e)) => Err(e),
            _ => Err(failed()),
        }
    }

    fn broadcast(&self, network: &str, tx: &bitcoin::Transaction) -> std::result::Result<bitcoin::Txid, PwcError> {
        let mut a = Arena::default();
        let (n, tx) = (a.str(network), a.bytes(bitcoin::consensus::serialize(tx)));
        match self.call("broadcast", Kind::Txid, |out| unsafe {
            cb!(self.broadcast)(self.ctx(), n, tx, out)
        }) {
            Some(Outcome::Txid(t)) => Ok(t),
            Some(Outcome::Error(e)) => Err(e),
            _ => Err(failed()),
        }
    }
}
