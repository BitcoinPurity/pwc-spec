// A TypeScript backend that forwards to the in-memory one, records each method called and can be made to fail.
import type {
  AccountInfo,
  AddressRecord,
  Balance,
  CreatedPsbt,
  CreateRequest,
  MaybePromise,
  MemoryBackend,
  MessageFormat,
  OutPoint,
  SignedPsbt,
  TransactionRecord,
  TxOut,
  Utxo,
  WalletBackend,
  WalletInfo,
} from "../src/api.ts";

export class ForwardingBackend implements WalletBackend {
  readonly memory: MemoryBackend;
  readonly called = new Set<string>();
  /** A method's name mapped to what it throws. */
  readonly failures = new Map<string, unknown>();
  /** Runs inside `balance`, before it answers. */
  onBalance: () => void = () => {};
  /** Answer with Promises, as an asynchronous wallet does. */
  readonly async: boolean;

  constructor(memory: MemoryBackend, async = false) {
    this.memory = memory;
    this.async = async;
  }

  private enter(method: string): void {
    this.called.add(method);
    if (this.failures.has(method)) {
      throw this.failures.get(method);
    }
  }

  private answer<T>(method: string, f: () => T): MaybePromise<T> {
    if (!this.async) {
      this.enter(method);
      return f();
    }
    return new Promise((resolve) => setTimeout(resolve, 1)).then(() => {
      this.enter(method);
      return f();
    });
  }

  wallets(): MaybePromise<WalletInfo[]> {
    return this.answer("wallets", () => this.memory.wallets());
  }

  account(accountId: string): MaybePromise<AccountInfo | undefined> {
    return this.answer("account", () => this.memory.account(accountId));
  }

  balance(accountId: string, reserved: OutPoint[]): MaybePromise<Balance> {
    return this.answer("balance", () => {
      this.onBalance();
      return this.memory.balance(accountId, reserved);
    });
  }

  receiveAddress(accountId: string): MaybePromise<AddressRecord> {
    return this.answer("receiveAddress", () => this.memory.receiveAddress(accountId));
  }

  createAddress(accountId: string, label?: string): MaybePromise<AddressRecord> {
    return this.answer("createAddress", () => this.memory.createAddress(accountId, label));
  }

  addresses(accountId: string): MaybePromise<AddressRecord[]> {
    return this.answer("addresses", () => this.memory.addresses(accountId));
  }

  utxos(accountId: string, reserved: OutPoint[]): MaybePromise<Utxo[]> {
    return this.answer("utxos", () => this.memory.utxos(accountId, reserved));
  }

  transactions(accountId: string): MaybePromise<TransactionRecord[]> {
    return this.answer("transactions", () => this.memory.transactions(accountId));
  }

  ownsScript(accountId: string, scriptPubKey: Uint8Array): MaybePromise<boolean> {
    return this.answer("ownsScript", () => this.memory.ownsScript(accountId, scriptPubKey));
  }

  isUnspent(accountId: string, outpoint: OutPoint): MaybePromise<boolean> {
    return this.answer("isUnspent", () => this.memory.isUnspent(accountId, outpoint));
  }

  feeEstimate(network: string, targetBlocks: number): MaybePromise<number | undefined> {
    return this.answer("feeEstimate", () => this.memory.feeEstimate(network, targetBlocks));
  }

  createPsbt(accountId: string, request: CreateRequest, excluded: OutPoint[]): MaybePromise<CreatedPsbt> {
    return this.answer("createPsbt", () => this.memory.createPsbt(accountId, request, excluded));
  }

  ownedOutput(accountId: string, outpoint: OutPoint): MaybePromise<TxOut | undefined> {
    return this.answer("ownedOutput", () => this.memory.ownedOutput(accountId, outpoint));
  }

  signPsbt(accountId: string, psbt: Uint8Array, inputs: number[]): MaybePromise<SignedPsbt> {
    return this.answer("signPsbt", () => this.memory.signPsbt(accountId, psbt, inputs));
  }

  signMessage(accountId: string, scriptPubKey: Uint8Array, message: string, format: MessageFormat): MaybePromise<Uint8Array> {
    return this.answer("signMessage", () => this.memory.signMessage(accountId, scriptPubKey, message, format));
  }

  broadcast(network: string, transaction: Uint8Array): MaybePromise<string> {
    return this.answer("broadcast", () => this.memory.broadcast(network, transaction));
  }
}
