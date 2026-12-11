// The Provider: Core semantics, state and approval flow, implemented by the Rust library.
import { foreign, type WalletBackend } from "./backend";
import { call } from "./errors";
import { defaultConfig as nativeDefaultConfig, NativeProvider, type NativeProviderInterface } from "./generated";
import { MemoryBackend, memories } from "./memory";
import { prompt, type PromptHandler } from "./prompts";
import type * as T from "./types";

/** The native Provider of each `Provider`, for the servers. */
export const providers = new WeakMap<Provider, NativeProviderInterface>();

/** The configuration of the Rust library; each call gives a new object. */
export function defaultConfig(): T.Config {
  return nativeDefaultConfig();
}

export type ProviderOptions = {
  backend: WalletBackend;
  onPrompt: PromptHandler;
  /** What it leaves out takes the default of the Rust library. */
  config?: T.ConfigOptions;
  /** A state of `saveState`. Operations that were waiting for the User fail with a retryable `INTERNAL_ERROR`. */
  state?: string;
};

/**
 * Hands each prompt to the host, one at a time, until the Provider is closed. Each step is its own callback, so that
 * nothing here keeps a delivered prompt from being garbage-collected while the next is awaited.
 */
function deliver(native: NativeProviderInterface, onPrompt: PromptHandler): void {
  void native.nextPrompt().then(async (p) => {
    if (p === undefined) {
      return;
    }
    try {
      await onPrompt(prompt(p));
    } catch (e) {
      console.error("onPrompt failed:", e);
    }
    deliver(native, onPrompt);
  });
}

/**
 * A PWC Provider: Core v0.2.1 semantics, state and approval flow, implemented by the Rust library. Serve it with
 * `RemoteServer`.
 */
export class Provider {
  private readonly native: NativeProviderInterface;

  private constructor(native: NativeProviderInterface) {
    this.native = native;
    providers.set(this, native);
  }

  /**
   * An invalid option throws `TypeError`; a state that cannot be restored throws `StateError`. `onPrompt` receives
   * the prompts from now on.
   */
  static create(options: ProviderOptions): Provider {
    const { backend: b, config = {}, state } = options;
    const native = call(() =>
      b instanceof MemoryBackend
        ? NativeProvider.withMemory(memories.get(b)!, config, state)
        : NativeProvider.withBackend(foreign(b), config, state),
    );
    deliver(native, options.onPrompt);
    return new Provider(native);
  }

  /** The effective configuration; a copy. */
  get config(): T.Config {
    return call(() => this.native.config());
  }

  /**
   * The paired Clients and their secrets, grants, Operations, idempotency records and reservations, as JSON text.
   * It contains secrets: keep it in the platform's secure storage.
   */
  saveState(): string {
    return call(() => this.native.saveState());
  }

  pairedClients(): T.PairedClient[] {
    return call(() => this.native.pairedClients());
  }

  /** Every grant, for the wallet's grant review interface (Core §6). */
  grants(): T.Grant[] {
    return call(() => this.native.grants()) as T.Grant[];
  }

  /** Revokes a grant from the wallet's own interface; false if there is no such grant. */
  revokeGrant(grantId: string): boolean {
    return call(() => this.native.revokeGrant(grantId));
  }

  /** Unpairs a Client from the wallet's own interface (REMOTE §6). Unpairing a delegator also deletes its websites. */
  unpairClient(clientId: string): void {
    call(() => this.native.unpairClient(clientId));
  }

  /** The websites of a delegator, private ones included; empty for a Client that is not a delegator. */
  delegatedPrincipals(clientId: string): T.DelegatedPrincipal[] {
    return call(() => this.native.delegatedPrincipals(clientId));
  }

  /**
   * Revokes a website of a delegator: deletes its delegated principal and grants, and ends its sessions; false if
   * `clientId` is not a delegated principal.
   */
  revokeDelegated(clientId: string): boolean {
    return call(() => this.native.revokeDelegated(clientId));
  }

  /** Reports a wallet change; authorized Clients receive the corresponding event. It returns at once. */
  notify(event: T.BackendEvent): void {
    const { type, ...fields } = event;
    call(() => this.native.notify({ kind: type, ...fields }));
  }

  /**
   * Ends the delivery of prompts: those not yet delivered and later ones are refused. Later calls throw
   * `Error("closed")`. A running `RemoteServer` keeps serving until it is closed.
   */
  close(): void {
    this.native.close();
  }
}
