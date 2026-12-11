// The Provider: Core semantics, state and approval flow, implemented by the Rust library.
import { backendDispatcher, type WalletBackend } from "./backend.ts";
import { call } from "./errors.ts";
import { MemoryBackend, memories } from "./memory.ts";
import { native, type NativeProvider } from "./native.ts";
import { promptDispatcher, type PromptHandler } from "./prompts.ts";
import type * as T from "./types.ts";

/** The native Provider of each `Provider`, for the servers. */
export const providers = new WeakMap<Provider, NativeProvider>();

/** The configuration of the Rust library; each call gives a new object. */
export function defaultConfig(): T.Config {
  return native.defaultConfig();
}

/** The limits of the API contract; each call gives a new object. */
export function defaultLimits(): T.Limits {
  return native.defaultConfig().limits;
}

/**
 * A PWC Provider: Core v0.2.1 semantics, state and approval flow, implemented by the Rust library. Serve it with
 * `LocalServer`, `RemoteServer` or both.
 */
export class Provider {
  readonly #native: NativeProvider;
  readonly #config: T.Config;

  private constructor(n: NativeProvider, config: T.Config) {
    this.#native = n;
    this.#config = config;
    providers.set(this, n);
  }

  /** An invalid configuration throws a `TypeError`. */
  static create(backend: WalletBackend, config: T.Config, prompts: PromptHandler): Provider {
    return Provider.#open(backend, config, prompts, null);
  }

  /**
   * Restores a Provider from a snapshot made by `saveState`; throws a `StateError` when it cannot. Operations that
   * were waiting for the User fail with a retryable `INTERNAL_ERROR`.
   */
  static withState(backend: WalletBackend, config: T.Config, prompts: PromptHandler, snapshot: Uint8Array): Provider {
    return Provider.#open(backend, config, prompts, snapshot);
  }

  static #open(b: WalletBackend, config: T.Config, prompts: PromptHandler, snapshot: Uint8Array | null): Provider {
    const memory = b instanceof MemoryBackend ? memories.get(b)! : null;
    const n = call(() =>
      native.NativeProvider.open(
        memory,
        memory ? null : backendDispatcher(b),
        config,
        promptDispatcher(prompts),
        snapshot,
      ),
    );
    return new Provider(n, structuredClone(config));
  }

  /**
   * The paired Clients and their secrets, grants, Operations, idempotency records and reservations. It contains
   * secrets: store it at least as safely as the wallet files (LOCAL §7).
   */
  saveState(): Uint8Array {
    return call(() => this.#native.saveState());
  }

  config(): T.Config {
    return structuredClone(this.#config);
  }

  pairedClients(): T.PairedClient[] {
    return call(() => this.#native.pairedClients());
  }

  /** Every grant, for the wallet's grant review interface (Core §6). */
  grants(): T.Grant[] {
    return call(() => this.#native.grants());
  }

  /** Revokes a grant from the wallet's own interface; false if there is no such grant. */
  revokeGrant(grantId: string): boolean {
    return call(() => this.#native.revokeGrant(grantId));
  }

  /**
   * Unpairs a Client from the wallet's own interface; same effect as `local.unpair` (LOCAL §5.7) or
   * `remote.unpair` (REMOTE §6). Unpairing a delegator also deletes its delegated principals.
   */
  unpairClient(clientId: string): void {
    call(() => this.#native.unpairClient(clientId));
  }

  /**
   * The websites of a delegator, private ones included, for the wallet to list and revoke one by one; empty for a
   * Client that is not a delegator.
   */
  delegatedPrincipals(clientId: string): T.DelegatedPrincipal[] {
    return call(() => this.#native.delegatedPrincipals(clientId));
  }

  /**
   * Revokes a website of a delegator: deletes its delegated principal and grants, and ends its sessions; false if
   * `clientId` is not a delegated principal.
   */
  revokeDelegated(clientId: string): boolean {
    return call(() => this.#native.revokeDelegated(clientId));
  }

  /**
   * Reports a wallet change; authorized Clients receive the corresponding event. The event is queued and delivered
   * by a Provider thread, so this returns at once; it may be called from inside a `WalletBackend` method.
   */
  notify(event: T.BackendEvent): void {
    call(() => this.#native.notify(event));
  }

  /** Releases this handle. Servers and their open connections keep the Provider running until they end. */
  close(): void {
    this.#native.close();
  }
}
