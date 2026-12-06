//! A wallet backend for tests of waiting backend calls.
#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak};
use std::time::Duration;

use pwc_provider::backend::*;
use pwc_provider::error::PwcError;
use pwc_provider::memory::MemoryBackend;
use pwc_provider::provider::Provider;
use pwc_provider::types::{Id, MessageFormat, Text};

/// The in-memory backend, with `balance` able to wait, call `notify` or panic, and a count of concurrent calls.
pub struct Probe {
    pub memory: Arc<MemoryBackend>,
    pub hold: Mutex<bool>,
    pub released: Condvar,
    pub entered: AtomicBool,
    pub notify: OnceLock<Weak<Provider>>,
    pub panic: AtomicBool,
    pub active: AtomicUsize,
    pub max: AtomicUsize,
}

impl Probe {
    pub fn new() -> Arc<Probe> {
        Arc::new(Probe {
            memory: Arc::new(MemoryBackend::demo()),
            hold: Mutex::new(false),
            released: Condvar::new(),
            entered: AtomicBool::new(false),
            notify: OnceLock::new(),
            panic: AtomicBool::new(false),
            active: AtomicUsize::new(0),
            max: AtomicUsize::new(0),
        })
    }

    fn call<T>(&self, f: impl FnOnce() -> T) -> T {
        let n = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.max.fetch_max(n, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(1));
        let v = f();
        self.active.fetch_sub(1, Ordering::SeqCst);
        v
    }

    pub fn set_hold(&self, hold: bool) {
        *self.hold.lock().unwrap() = hold;
        self.released.notify_all();
    }
}

impl WalletBackend for Probe {
    fn wallets(&self) -> Vec<WalletInfo> {
        self.call(|| self.memory.wallets())
    }
    fn account(&self, account_id: &str) -> Option<AccountInfo> {
        self.call(|| self.memory.account(account_id))
    }
    fn balance(&self, account_id: &str, reserved: &Reserved) -> Result<Balance, PwcError> {
        self.call(|| {
            assert!(!self.panic.load(Ordering::SeqCst), "backend panic");
            if let Some(p) = self.notify.get().and_then(Weak::upgrade) {
                p.notify(BackendEvent::BalanceChanged {
                    account_id: Id(account_id.into()),
                });
            }
            self.entered.store(true, Ordering::SeqCst);
            let mut hold = self.hold.lock().unwrap();
            while *hold {
                hold = self.released.wait(hold).unwrap();
            }
            drop(hold);
            self.memory.balance(account_id, reserved)
        })
    }
    fn receive_address(&self, account_id: &str) -> Result<AddressRecord, PwcError> {
        self.call(|| self.memory.receive_address(account_id))
    }
    fn create_address(&self, account_id: &str, label: Option<&Text>) -> Result<AddressRecord, PwcError> {
        self.call(|| self.memory.create_address(account_id, label))
    }
    fn addresses(&self, account_id: &str) -> Vec<AddressRecord> {
        self.call(|| self.memory.addresses(account_id))
    }
    fn utxos(&self, account_id: &str, reserved: &Reserved) -> Result<Vec<Utxo>, PwcError> {
        self.call(|| self.memory.utxos(account_id, reserved))
    }
    fn transactions(&self, account_id: &str) -> Result<Vec<TransactionRecord>, PwcError> {
        self.call(|| self.memory.transactions(account_id))
    }
    fn owns_script(&self, account_id: &str, script: &bitcoin::Script) -> bool {
        self.call(|| self.memory.owns_script(account_id, script))
    }
    fn is_unspent(&self, account_id: &str, outpoint: &bitcoin::OutPoint) -> bool {
        self.call(|| self.memory.is_unspent(account_id, outpoint))
    }
    fn fee_estimate(&self, network: &str, target_blocks: u64) -> Option<u64> {
        self.call(|| self.memory.fee_estimate(network, target_blocks))
    }
    fn create_psbt(
        &self,
        account_id: &str,
        request: &CreateRequest,
        excluded: &Reserved,
    ) -> Result<CreatedPsbt, PwcError> {
        self.call(|| self.memory.create_psbt(account_id, request, excluded))
    }
    fn owned_output(&self, account_id: &str, outpoint: &bitcoin::OutPoint) -> Option<bitcoin::TxOut> {
        self.call(|| self.memory.owned_output(account_id, outpoint))
    }
    fn sign_psbt(&self, account_id: &str, psbt: &mut bitcoin::Psbt, inputs: &[usize]) -> Result<Vec<u32>, PwcError> {
        self.call(|| self.memory.sign_psbt(account_id, psbt, inputs))
    }
    fn sign_message(
        &self,
        account_id: &str,
        script: &bitcoin::Script,
        message: &str,
        format: MessageFormat,
    ) -> Result<Vec<u8>, PwcError> {
        self.call(|| self.memory.sign_message(account_id, script, message, format))
    }
    fn broadcast(&self, network: &str, tx: &bitcoin::Transaction) -> Result<bitcoin::Txid, PwcError> {
        self.call(|| self.memory.broadcast(network, tx))
    }
}

/// Lets a held call go on even if the test fails, so that the runtime can shut down.
pub struct Release(pub Arc<Probe>);

impl Drop for Release {
    fn drop(&mut self) {
        self.0.set_hold(false);
    }
}
