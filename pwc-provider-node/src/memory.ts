// The in-memory wallet of the Rust library.
import type { WalletBackend } from "./backend.ts";
import { call } from "./errors.ts";
import { native, type NativeMemory } from "./native.ts";
import type * as T from "./types.ts";

/** The native wallet of each `MemoryBackend`, which a Provider uses without JavaScript calls. */
export const memories = new WeakMap<MemoryBackend, NativeMemory>();

/**
 * The in-memory wallet of the Rust library: simulated wallets and one simulated chain per network. Given to
 * `Provider.create` it is used without JavaScript calls. An unknown identifier given to a simulation control throws
 * and leaves the backend unusable. Its methods answer synchronously.
 */
export class MemoryBackend implements WalletBackend {
  readonly #native: NativeMemory;

  private constructor(m: NativeMemory) {
    this.#native = m;
    memories.set(this, m);
  }

  /**
   * Per network: a software wallet with a P2WPKH and a P2PKH account and a watch-only wallet with one P2WPKH
   * account, each funded with confirmed coins; tips at height 1000.
   */
  static demo(): MemoryBackend {
    return new MemoryBackend(native.NativeMemory.demo());
  }

  /** Releases the wallet; later calls throw. A Provider that uses it keeps it until the Provider is closed. */
  close(): void {
    this.#native.close();
  }

  // Simulation controls

  addWallet(walletId: string, name: string, network: string, kind: T.WalletKind): string {
    return call(() => this.#native.addWallet(walletId, name, network, kind));
  }

  addAccount(walletId: string, accountId: string, name: string, scriptType: T.ScriptType, canSign: boolean): string {
    return call(() => this.#native.addAccount(walletId, accountId, name, scriptType, canSign));
  }

  setWalletState(walletId: string, state: T.WalletState): void {
    call(() => this.#native.setWalletState(walletId, state));
  }

  /** A payment of `value` satoshis to the account from a third party; returns its txid. */
  receive(accountId: string, value: number, confirmations: number): string {
    return call(() => this.#native.receive(accountId, value, confirmations, false));
  }

  /** A coinbase output to the account; returns its txid. */
  receiveCoinbase(accountId: string, value: number, confirmations: number): string {
    return call(() => this.#native.receive(accountId, value, confirmations, true));
  }

  /** A pending payment to the account that double-spends the input of the pending payment `txid`. */
  receiveConflicting(accountId: string, txid: string, value: number): string {
    return call(() => this.#native.receiveConflicting(accountId, txid, value));
  }

  replace(network: string, txid: string, by: string): void {
    call(() => this.#native.replace(network, txid, by));
  }

  dropPending(network: string, txid: string): void {
    call(() => this.#native.dropPending(network, txid));
  }

  /** Mines `blocks` blocks; the first confirms every active pending transaction. */
  mine(network: string, blocks: number): void {
    call(() => this.#native.mine(network, blocks));
  }

  reorg(network: string, depth: number): void {
    call(() => this.#native.reorg(network, depth));
  }

  setOffline(network: string, offline: boolean): void {
    call(() => this.#native.setOffline(network, offline));
  }

  /** The wallet's fee estimate in sat/kvB; null when it has none. */
  setFeeEstimate(network: string, satPerKvb: number | null): void {
    call(() => this.#native.setFeeEstimate(network, satPerKvb));
  }

  /** The User spends an output of the account from the wallet itself, paying `value` to a third party. */
  spendByUser(accountId: string, outpoint: T.OutPoint, value: number): string {
    return call(() => this.#native.spendByUser(accountId, outpoint, value));
  }

  tip(network: string): number {
    return call(() => this.#native.tip(network));
  }

  // WalletBackend

  wallets(): T.WalletInfo[] {
    return call(() => this.#native.wallets());
  }

  wallet(walletId: string): T.WalletInfo | null {
    return call(() => this.#native.wallet(walletId));
  }

  account(accountId: string): T.AccountInfo | null {
    return call(() => this.#native.account(accountId));
  }

  balance(accountId: string, reserved: T.OutPoint[]): T.Balance {
    return call(() => this.#native.balance(accountId, reserved));
  }

  receiveAddress(accountId: string): T.AddressRecord {
    return call(() => this.#native.receiveAddress(accountId));
  }

  createAddress(accountId: string, label: string | null): T.AddressRecord {
    return call(() => this.#native.createAddress(accountId, label));
  }

  addresses(accountId: string): T.AddressRecord[] {
    return call(() => this.#native.addresses(accountId));
  }

  utxos(accountId: string, reserved: T.OutPoint[]): T.Utxo[] {
    return call(() => this.#native.utxos(accountId, reserved));
  }

  transactions(accountId: string): T.TransactionRecord[] {
    return call(() => this.#native.transactions(accountId));
  }

  ownsScript(accountId: string, scriptPubKey: Uint8Array): boolean {
    return call(() => this.#native.ownsScript(accountId, scriptPubKey));
  }

  isUnspent(accountId: string, outpoint: T.OutPoint): boolean {
    return call(() => this.#native.isUnspent(accountId, outpoint));
  }

  feeEstimate(network: string, targetBlocks: number): number | null {
    return call(() => this.#native.feeEstimate(network, targetBlocks));
  }

  createPsbt(accountId: string, request: T.CreateRequest, excluded: T.OutPoint[]): T.CreatedPsbt {
    return call(() => this.#native.createPsbt(accountId, request, excluded));
  }

  ownedOutput(accountId: string, outpoint: T.OutPoint): T.TxOut | null {
    return call(() => this.#native.ownedOutput(accountId, outpoint));
  }

  signPsbt(accountId: string, psbt: Uint8Array, inputs: number[]): T.SignedPsbt {
    return call(() => this.#native.signPsbt(accountId, psbt, inputs));
  }

  signMessage(accountId: string, scriptPubKey: Uint8Array, message: string, format: T.MessageFormat): Uint8Array {
    return call(() => this.#native.signMessage(accountId, scriptPubKey, message, format));
  }

  broadcast(network: string, transaction: Uint8Array): string {
    return call(() => this.#native.broadcast(network, transaction));
  }
}
