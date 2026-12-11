// The native library: `natives/<os>-<arch>/pwc_provider_node.node` of the package, or the file that
// PWC_PROVIDER_NODE_LIBRARY names. Internal to the SDK.
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import type * as T from "./types.ts";

export const LIBRARY = "pwc_provider_node.node";

const OS: Record<string, string> = { linux: "linux", darwin: "macos", win32: "windows" };
const ARCH: Record<string, string> = { x64: "x86_64", arm64: "aarch64" };

/** This platform as `<os>-<arch>`, the directory of its library in `natives/`. */
export function platform(): string {
  return `${OS[process.platform] ?? process.platform}-${ARCH[process.arch] ?? process.arch}`;
}

export const loadedFrom: string =
  process.env.PWC_PROVIDER_NODE_LIBRARY ||
  join(dirname(fileURLToPath(import.meta.url)), "..", "natives", platform(), LIBRARY);

/** The arguments of a backend method; those the method does not take are null. */
export type BackendCall = {
  method: BackendMethod;
  accountId: string | null;
  walletId: string | null;
  network: string | null;
  reserved: T.OutPoint[] | null;
  label: string | null;
  scriptPubKey: Uint8Array | null;
  outpoint: T.OutPoint | null;
  targetBlocks: number | null;
  request: T.CreateRequest | null;
  psbt: Uint8Array | null;
  inputs: number[] | null;
  message: string | null;
  format: T.MessageFormat | null;
  transaction: Uint8Array | null;
};

export type BackendMethod =
  | "wallets"
  | "wallet"
  | "account"
  | "balance"
  | "receiveAddress"
  | "createAddress"
  | "addresses"
  | "utxos"
  | "transactions"
  | "ownsScript"
  | "isUnspent"
  | "feeEstimate"
  | "createPsbt"
  | "ownedOutput"
  | "signPsbt"
  | "signMessage"
  | "broadcast";

/** The answer to a backend call: one method per backend method, each taking that method's value. */
export type BackendReply = { [M in BackendMethod]: (value: unknown) => void } & {
  error(code: string, message: string, details: string | null, retryable: boolean | null): void;
  fail(): void;
};

export type NativePrompt = {
  kind: "pairing" | "remotePairing" | "permissions" | "signPsbt" | "signMessage";
  text: string;
  pairing: T.PairingRequest | null;
  remotePairing: T.RemotePairingRequest | null;
  delegator: boolean;
  permissions: T.PermissionRequest | null;
  signPsbt: T.PsbtSignRequest | null;
  signMessage: T.MessageSignRequest | null;
};

export interface PromptReply {
  isWithdrawn(): boolean;
  answer(approve: boolean): boolean;
  grant(choice: T.GrantChoice): boolean;
}

export interface NativeMemory {
  close(): void;
  addWallet(walletId: string, name: string, network: string, kind: string): string;
  addAccount(walletId: string, accountId: string, name: string, scriptType: string, canSign: boolean): string;
  setWalletState(walletId: string, state: string): void;
  receive(accountId: string, value: number, confirmations: number, coinbase: boolean): string;
  receiveConflicting(accountId: string, txid: string, value: number): string;
  replace(network: string, txid: string, by: string): void;
  dropPending(network: string, txid: string): void;
  mine(network: string, blocks: number): void;
  reorg(network: string, depth: number): void;
  setOffline(network: string, offline: boolean): void;
  setFeeEstimate(network: string, satPerKvb: number | null): void;
  spendByUser(accountId: string, outpoint: T.OutPoint, value: number): string;
  tip(network: string): number;
  wallets(): T.WalletInfo[];
  wallet(walletId: string): T.WalletInfo | null;
  account(accountId: string): T.AccountInfo | null;
  balance(accountId: string, reserved: T.OutPoint[]): T.Balance;
  receiveAddress(accountId: string): T.AddressRecord;
  createAddress(accountId: string, label: string | null): T.AddressRecord;
  addresses(accountId: string): T.AddressRecord[];
  utxos(accountId: string, reserved: T.OutPoint[]): T.Utxo[];
  transactions(accountId: string): T.TransactionRecord[];
  ownsScript(accountId: string, scriptPubKey: Uint8Array): boolean;
  isUnspent(accountId: string, outpoint: T.OutPoint): boolean;
  feeEstimate(network: string, targetBlocks: number): number | null;
  createPsbt(accountId: string, request: T.CreateRequest, excluded: T.OutPoint[]): T.CreatedPsbt;
  ownedOutput(accountId: string, outpoint: T.OutPoint): T.TxOut | null;
  signPsbt(accountId: string, psbt: Uint8Array, inputs: number[]): T.SignedPsbt;
  signMessage(accountId: string, scriptPubKey: Uint8Array, message: string, format: string): Uint8Array;
  broadcast(network: string, transaction: Uint8Array): string;
}

export interface NativeProvider {
  saveState(): Uint8Array;
  pairedClients(): T.PairedClient[];
  grants(): T.Grant[];
  revokeGrant(grantId: string): boolean;
  unpairClient(clientId: string): void;
  delegatedPrincipals(clientId: string): T.DelegatedPrincipal[];
  revokeDelegated(clientId: string): boolean;
  notify(event: T.BackendEvent): void;
  close(): void;
}

export interface NativeLocalServer {
  path(): string;
  close(): Promise<void>;
}

export interface NativeRemoteServer {
  pair(uri: string): Promise<T.PairedClient>;
  close(): void;
}

export interface NativeLoopbackRelay {
  url(): string;
  close(): Promise<void>;
}

interface NativeModule {
  defaultConfig(): T.Config;
  defaultDirectory(): string | null;
  NativeMemory: { demo(): NativeMemory };
  NativeProvider: {
    open(
      memory: NativeMemory | null,
      backend: ((call: BackendCall, reply: BackendReply) => void) | null,
      config: T.Config,
      prompts: (prompt: NativePrompt, reply: PromptReply) => void,
      snapshot: Uint8Array | null,
    ): NativeProvider;
  };
  NativeLocalServer: { start(provider: NativeProvider, directory: string | null, providerId: string): NativeLocalServer };
  NativeRemoteServer: { start(provider: NativeProvider, providerId: string, relays: string[]): NativeRemoteServer };
  NativeLoopbackRelay: { start(port: number): Promise<NativeLoopbackRelay> };
}

export const native = createRequire(import.meta.url)(loadedFrom) as NativeModule;
