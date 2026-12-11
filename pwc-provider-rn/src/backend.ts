// The wallet the Provider serves, and its adapter to the binding's ForeignBackend.
import { PwcError } from "./errors";
import { NativeError, type ForeignBackend } from "./generated";
import type * as T from "./types";

/**
 * The host's wallet, Core §4. Each method returns its value or a Promise of it; a method fails a request by
 * throwing a `PwcError`. `MemoryBackend` is one.
 */
export interface WalletBackend {
  wallets(): T.MaybePromise<T.WalletInfo[]>;
  /** Defaults to the wallet of that identifier among `wallets()`. */
  wallet?(walletId: string): T.MaybePromise<T.WalletInfo | undefined>;
  account(accountId: string): T.MaybePromise<T.AccountInfo | undefined>;
  /** `reserved`: outputs held by the Provider's reservations, to be counted as locked. */
  balance(accountId: string, reserved: T.OutPoint[]): T.MaybePromise<T.Balance>;
  receiveAddress(accountId: string): T.MaybePromise<T.AddressRecord>;
  createAddress(accountId: string, label?: string): T.MaybePromise<T.AddressRecord>;
  addresses(accountId: string): T.MaybePromise<T.AddressRecord[]>;
  utxos(accountId: string, reserved: T.OutPoint[]): T.MaybePromise<T.Utxo[]>;
  transactions(accountId: string): T.MaybePromise<T.TransactionRecord[]>;
  ownsScript(accountId: string, scriptPubKey: Uint8Array): T.MaybePromise<boolean>;
  isUnspent(accountId: string, outpoint: T.OutPoint): T.MaybePromise<boolean>;
  /** sat/kvB; undefined when the wallet has no estimate. */
  feeEstimate(network: string, targetBlocks: number): T.MaybePromise<number | undefined>;
  createPsbt(accountId: string, request: T.CreateRequest, excluded: T.OutPoint[]): T.MaybePromise<T.CreatedPsbt>;
  ownedOutput(accountId: string, outpoint: T.OutPoint): T.MaybePromise<T.TxOut | undefined>;
  signPsbt(accountId: string, psbt: Uint8Array, inputs: number[]): T.MaybePromise<T.SignedPsbt>;
  signMessage(
    accountId: string,
    scriptPubKey: Uint8Array,
    message: string,
    format: T.MessageFormat,
  ): T.MaybePromise<Uint8Array>;
  /** Returns the txid. */
  broadcast(network: string, transaction: Uint8Array): T.MaybePromise<string>;
}

const PREFIX = "pwc-provider-rn: the wallet backend's";

/**
 * The backend as the binding calls it: each method awaits the host's and turns its exceptions into the binding's
 * errors. Another exception than a `PwcError` is printed.
 */
export function foreign(b: WalletBackend): ForeignBackend {
  async function run<V>(method: string, f: () => T.MaybePromise<V>): Promise<V> {
    try {
      return await f();
    } catch (e) {
      if (e instanceof PwcError) {
        const details = e.details === undefined ? undefined : JSON.stringify(e.details);
        throw new NativeError.Pwc({ code: e.code, message: e.message, details, retryable: e.retryable });
      }
      console.error(`${PREFIX} ${method} threw:`, e);
      throw new NativeError.Failed({ message: String(e) });
    }
  }
  return {
    wallets: () => run("wallets", () => b.wallets()),
    wallet: (walletId) =>
      run("wallet", async () => (b.wallet ? b.wallet(walletId) : (await b.wallets()).find((w) => w.walletId === walletId))),
    account: (accountId) => run("account", () => b.account(accountId)),
    balance: (accountId, reserved) => run("balance", () => b.balance(accountId, reserved)),
    receiveAddress: (accountId) => run("receiveAddress", () => b.receiveAddress(accountId)),
    createAddress: (accountId, label) => run("createAddress", () => b.createAddress(accountId, label)),
    addresses: (accountId) => run("addresses", () => b.addresses(accountId)),
    utxos: (accountId, reserved) => run("utxos", () => b.utxos(accountId, reserved)),
    transactions: (accountId) => run("transactions", () => b.transactions(accountId)),
    ownsScript: (accountId, scriptPubKey) => run("ownsScript", () => b.ownsScript(accountId, scriptPubKey)),
    isUnspent: (accountId, outpoint) => run("isUnspent", () => b.isUnspent(accountId, outpoint)),
    feeEstimate: (network, targetBlocks) => run("feeEstimate", () => b.feeEstimate(network, targetBlocks)),
    createPsbt: (accountId, request, excluded) => run("createPsbt", () => b.createPsbt(accountId, request, excluded)),
    ownedOutput: (accountId, outpoint) => run("ownedOutput", () => b.ownedOutput(accountId, outpoint)),
    signPsbt: (accountId, psbt, inputs) => run("signPsbt", () => b.signPsbt(accountId, psbt, inputs)),
    signMessage: (accountId, scriptPubKey, message, format) =>
      run("signMessage", () => b.signMessage(accountId, scriptPubKey, message, format as T.MessageFormat)),
    broadcast: (network, transaction) => run("broadcast", () => b.broadcast(network, transaction)),
    report: async (method, message) => console.error(`${PREFIX} ${method} gave an invalid value: ${message}`),
  };
}
