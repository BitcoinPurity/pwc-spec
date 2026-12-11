// The wallet the Provider serves.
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
