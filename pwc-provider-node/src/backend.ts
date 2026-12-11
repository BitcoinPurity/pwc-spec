// The wallet behind the Provider, and the bridge from the native library's calls to a JavaScript backend.
import { PwcError } from "./errors.ts";
import type { BackendCall, BackendReply } from "./native.ts";
import type * as T from "./types.ts";

/**
 * The wallet behind the Provider: inventory, chain data, keys and broadcast. The methods are those of the Rust
 * `WalletBackend` trait; they are called on the main thread, one at a time, and may answer with a Promise. Account
 * data methods are called only for existing accounts of readable wallets.
 *
 * A method that has not answered holds up the other Core requests, which all need the backend, but not the
 * handshake, pairing, the answers to prompts, `Provider.notify` or the host's own calls on the `Provider`. A method
 * may call `Provider.notify`.
 *
 * A `PwcError` thrown by `balance`, `receiveAddress`, `createAddress`, `utxos`, `transactions`, `createPsbt`,
 * `signPsbt`, `signMessage` or `broadcast` becomes the request's error; any other exception, and an invalid value,
 * gives `INTERNAL_ERROR`. The other methods are treated as answering nothing (an empty list, null or false) when
 * they throw. The exception is printed in both cases.
 */
export interface WalletBackend {
  wallets(): T.MaybePromise<T.WalletInfo[]>;

  /** Optional: by default, the wallet of `wallets()` with this identifier. */
  wallet?(walletId: string): T.MaybePromise<T.WalletInfo | null>;

  account(accountId: string): T.MaybePromise<T.AccountInfo | null>;

  /** `reserved` outpoints are reported as locked (Core §8.3). */
  balance(accountId: string, reserved: T.OutPoint[]): T.MaybePromise<T.Balance>;

  /** The current receive address; repeated calls may return the same one. */
  receiveAddress(accountId: string): T.MaybePromise<T.AddressRecord>;

  createAddress(accountId: string, label: string | null): T.MaybePromise<T.AddressRecord>;

  addresses(accountId: string): T.MaybePromise<T.AddressRecord[]>;

  utxos(accountId: string, reserved: T.OutPoint[]): T.MaybePromise<T.Utxo[]>;

  /** Newest first. */
  transactions(accountId: string): T.MaybePromise<T.TransactionRecord[]>;

  ownsScript(accountId: string, scriptPubKey: Uint8Array): T.MaybePromise<boolean>;

  /** Whether the outpoint is an effective unspent output of the account. */
  isUnspent(accountId: string, outpoint: T.OutPoint): T.MaybePromise<boolean>;

  /** The wallet's fee estimate in sat/kvB, null if it cannot compute one now. */
  feeEstimate(network: string, targetBlocks: number): T.MaybePromise<number | null>;

  /** Selects coins and builds an unsigned PSBT; `excluded` outpoints are not selected. */
  createPsbt(accountId: string, request: T.CreateRequest, excluded: T.OutPoint[]): T.MaybePromise<T.CreatedPsbt>;

  /** The account's output at `outpoint` on the account's network, if the account owns it. */
  ownedOutput(accountId: string, outpoint: T.OutPoint): T.MaybePromise<T.TxOut | null>;

  /**
   * Adds the account's `SIGHASH_ALL` signatures to the given inputs, whose `witness_utxo` is set. The returned
   * PSBT replaces the given one.
   */
  signPsbt(accountId: string, psbt: Uint8Array, inputs: number[]): T.MaybePromise<T.SignedPsbt>;

  /** Signs the exact UTF-8 bytes of `message` with the account key of `scriptPubKey`. */
  signMessage(
    accountId: string,
    scriptPubKey: Uint8Array,
    message: string,
    format: T.MessageFormat,
  ): T.MaybePromise<Uint8Array>;

  /**
   * Submits a transaction in consensus serialization and returns its txid; `TRANSACTION_REJECTED` or
   * `NETWORK_UNAVAILABLE` on failure.
   */
  broadcast(network: string, transaction: Uint8Array): T.MaybePromise<string>;
}

async function invoke(b: WalletBackend, c: BackendCall): Promise<unknown> {
  const account = c.accountId!;
  switch (c.method) {
    case "wallets":
      return b.wallets();
    case "wallet":
      if (b.wallet) {
        return b.wallet(c.walletId!);
      }
      return (await b.wallets()).find((w) => w.walletId === c.walletId) ?? null;
    case "account":
      return b.account(account);
    case "balance":
      return b.balance(account, c.reserved!);
    case "receiveAddress":
      return b.receiveAddress(account);
    case "createAddress":
      return b.createAddress(account, c.label);
    case "addresses":
      return b.addresses(account);
    case "utxos":
      return b.utxos(account, c.reserved!);
    case "transactions":
      return b.transactions(account);
    case "ownsScript":
      return b.ownsScript(account, c.scriptPubKey!);
    case "isUnspent":
      return b.isUnspent(account, c.outpoint!);
    case "feeEstimate":
      return b.feeEstimate(c.network!, c.targetBlocks!);
    case "createPsbt":
      return b.createPsbt(account, c.request!, c.reserved!);
    case "ownedOutput":
      return b.ownedOutput(account, c.outpoint!);
    case "signPsbt":
      return b.signPsbt(account, c.psbt!, c.inputs!);
    case "signMessage":
      return b.signMessage(account, c.scriptPubKey!, c.message!, c.format!);
    case "broadcast":
      return b.broadcast(c.network!, c.transaction!);
  }
}

async function answer(b: WalletBackend, c: BackendCall, reply: BackendReply): Promise<void> {
  try {
    let value: unknown;
    try {
      value = await invoke(b, c);
    } catch (e) {
      if (!(e instanceof PwcError)) {
        console.error(`pwc-provider: the JavaScript wallet backend's ${c.method} threw:`, e);
        reply.fail();
        return;
      }
      reply.error(e.code, e.message, e.details === null ? null : JSON.stringify(e.details), e.retryable);
      return;
    }
    reply[c.method](value);
  } catch (e) {
    const message = e instanceof Error ? e.message : String(e);
    console.error(`pwc-provider: the JavaScript wallet backend's ${c.method} gave an invalid answer: ${message}`);
    reply.fail();
  }
}

/** The function the native library calls with each backend call. */
export function backendDispatcher(b: WalletBackend): (c: BackendCall, reply: BackendReply) => void {
  return (c, reply) => void answer(b, c, reply);
}
