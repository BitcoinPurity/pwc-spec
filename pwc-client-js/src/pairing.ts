// An established pairing (REMOTE §4.5 to §8): requests, events and the methods of this profile.
import { fromHex, randomBytes, toHex } from "./crypto.ts";
import { ClientError, PwcError, rpcError, unavailable } from "./errors.ts";
import { Listening, RelayConnection } from "./relay.ts";
import { deleteRecord, saveRecord, type Storage } from "./storage.ts";
import { relayList } from "./uri.ts";
import { Inbox, isId, isObject, split, TransportKey } from "./wire.ts";

const RESPONSE_WINDOW = 30_000;
const encoder = new TextEncoder();

/** The parameters of `remote.paired` that a pairing keeps (REMOTE §4.3). */
export type Paired = {
  client_id: string;
  session_id: string;
  pwc_version: string;
  provider_id: string;
  provider: { name: string; version: string };
  relays: string[];
  max_message_bytes: number;
  delegator?: true;
};

/** The principal of a delegated session (REMOTE §6.2). */
export type DelegatePrincipal = { kind: "web_origin"; origin: string; private: boolean };

/** An open delegated session. */
export type Delegate = { delegateId: string; clientId: string; sessionId: string; principal: DelegatePrincipal };

type DelegateRecord = { client_id: string; session_id: string; principal: DelegatePrincipal };

export type PairingRecord = {
  secret_key: string;
  provider_key: string;
  paired: Paired;
  client_relays: string[];
  /** Relays of a `remote.updateRelays` not yet acknowledged; the wallet may already use them. */
  pending_relays?: string[];
  seen: [number, string][];
  delegates: Record<string, DelegateRecord>;
};

/** Core §4.8. */
export type PwcEvent = {
  event_id: string;
  event_type: string;
  occurred_at: string;
  account_id?: string;
  operation_id?: string;
  payload: unknown;
};

function isEvent(v: unknown): v is PwcEvent {
  return (
    isObject(v) &&
    typeof v.event_id === "string" &&
    typeof v.event_type === "string" &&
    typeof v.occurred_at === "string" &&
    "payload" in v
  );
}

type Response = Record<string, unknown>;
type Pending = {
  /** Applies the response to the pairing before it is saved; returns the result or throws the error. */
  apply(response: Response): unknown;
  resolve(value: unknown): void;
  reject(error: unknown): void;
  timer: ReturnType<typeof setTimeout>;
  unpair: boolean;
};

function result(response: Response): unknown {
  if ("error" in response) {
    throw rpcError(response.error);
  }
  return response.result;
}

function closed(): ClientError {
  return new ClientError("closed", "The pairing has ended.");
}

/** The Core methods by name (PWC-REGISTRY-001). */
const CORE_METHODS = {
  getCapabilities: "pwc.getCapabilities",
  getSessionInfo: "session.getInfo",
  requestPermissions: "session.requestPermissions",
  getPermissions: "session.getPermissions",
  revokePermissions: "session.revokePermissions",
  listWallets: "wallet.list",
  listAccounts: "account.list",
  getBalance: "account.getBalance",
  getReceiveAddress: "address.getReceiveAddress",
  createAddress: "address.create",
  listAddresses: "address.list",
  listUtxos: "utxo.list",
  listTransactions: "transaction.list",
  getTransaction: "transaction.get",
  createPsbt: "psbt.create",
  releaseReservation: "psbt.releaseReservation",
  signPsbt: "psbt.sign",
  combinePsbts: "psbt.combine",
  finalizePsbt: "psbt.finalize",
  broadcastTransaction: "transaction.broadcast",
  signMessage: "message.sign",
  verifyMessage: "message.verify",
  getOperation: "operation.get",
  cancelOperation: "operation.cancel",
} as const;

type CoreMethods = { [K in keyof typeof CORE_METHODS]: (params?: Record<string, unknown>) => Promise<unknown> };

export interface Pairing extends CoreMethods {}

/** A pairing with a wallet. Made by `Comparison.confirm` or `resume`. */
export class Pairing {
  /** The Client's transport public key, which also names the pairing in the storage. */
  readonly id: string;
  readonly #storage: Storage;
  readonly #record: PairingRecord;
  readonly #key: TransportKey;
  readonly #inbox: Inbox;
  #listening: Listening;
  #candidate: Listening | undefined;
  #publish: RelayConnection[];
  readonly #waiting = new Map<string, Pending>();
  // Messages are handled one at a time, each saved before it takes effect.
  #chain: Promise<void> = Promise.resolve();
  #updating: Promise<unknown> = Promise.resolve();
  #closed = false;
  readonly #listeners = new Set<(event: PwcEvent) => void>();
  readonly #delegatedListeners = new Set<(delegateId: string, event: PwcEvent) => void>();

  constructor(storage: Storage, id: string, record: PairingRecord, inbox?: Inbox, listening?: Listening) {
    this.id = id;
    this.#storage = storage;
    this.#record = record;
    this.#key = new TransportKey(fromHex(record.secret_key));
    this.#inbox = inbox ?? new Inbox(this.#key, record.seen);
    const relays = [...new Set([...record.client_relays, ...(record.pending_relays ?? [])])];
    this.#listening = listening ?? new Listening(relays, this.#key);
    this.#listening.onEvent = (e) => this.#received(e);
    this.#publish = this.#connect(record.paired.relays);
  }

  get clientId(): string {
    return this.#record.paired.client_id;
  }

  get sessionId(): string {
    return this.#record.paired.session_id;
  }

  /** Whether the wallet accepted this pairing as a delegator (REMOTE §4.6). */
  get delegator(): boolean {
    return this.#record.paired.delegator === true;
  }

  get provider(): { id: string; name: string; version: string } {
    const { provider_id, provider } = this.#record.paired;
    return { id: provider_id, name: provider.name, version: provider.version };
  }

  /** Any Core method; the Core methods are also functions of their own, such as `listWallets`. */
  request(method: string, params: Record<string, unknown> = {}): Promise<unknown> {
    return this.#call(method, params, result);
  }

  /** Calls `listener` with each `pwc.event`; returns the function that stops it. */
  onEvent(listener: (event: PwcEvent) => void): () => void {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  }

  async ping(): Promise<void> {
    await this.#call("remote.ping", {}, result);
  }

  /** Replaces the relays this Client listens on; it listens on them before it asks the wallet. */
  updateRelays(relays: string[]): Promise<void> {
    const step = this.#updating.then(() => this.#updateRelays(relays));
    this.#updating = step.catch(() => undefined);
    return step;
  }

  /** Ends the pairing in the wallet, then deletes it from the storage. */
  async unpair(): Promise<void> {
    await this.#call(
      "remote.unpair",
      {},
      (r) => {
        result(r);
        throw new ClientError("invalid_response", "remote.unpair did not return unpaired: true");
      },
      Date.now() + RESPONSE_WINDOW,
      true,
    );
  }

  /** The open delegated sessions, kept in the storage. */
  get delegates(): Delegate[] {
    return Object.entries(this.#record.delegates).map(([delegateId, d]) => ({
      delegateId,
      clientId: d.client_id,
      sessionId: d.session_id,
      principal: d.principal,
    }));
  }

  /** Opens a delegated session for a website; it is saved before its `delegateId` is returned. */
  openDelegate(principal: DelegatePrincipal): Promise<Omit<Delegate, "principal">> {
    if (!this.delegator) {
      return Promise.reject(new ClientError("not_delegator", "The wallet did not accept this pairing as a delegator."));
    }
    return this.#call("remote.openDelegate", { principal }, (r) => {
      const v = result(r);
      if (!isObject(v) || !isId(v.delegate_id) || !isId(v.client_id) || !isId(v.session_id)) {
        throw new ClientError("invalid_response", "remote.openDelegate returned an invalid result");
      }
      this.#record.delegates[v.delegate_id] = { client_id: v.client_id, session_id: v.session_id, principal };
      return { delegateId: v.delegate_id, clientId: v.client_id, sessionId: v.session_id };
    }) as Promise<Omit<Delegate, "principal">>;
  }

  /** Performs a Core method as the website of a delegated session. */
  delegated(delegateId: string, method: string, params: Record<string, unknown> = {}): Promise<unknown> {
    return this.#call("remote.delegated", { delegate_id: delegateId, method, params }, (r) =>
      this.#forgetIfUnknown(delegateId, r),
    );
  }

  async closeDelegate(delegateId: string): Promise<void> {
    await this.#call("remote.closeDelegate", { delegate_id: delegateId }, (r) => {
      const v = this.#forgetIfUnknown(delegateId, r);
      if (!isObject(v) || v.closed !== true) {
        throw new ClientError("invalid_response", "remote.closeDelegate did not return closed: true");
      }
      delete this.#record.delegates[delegateId];
    });
  }

  /** Calls `listener` with each event of a delegated session; returns the function that stops it. */
  onDelegatedEvent(listener: (delegateId: string, event: PwcEvent) => void): () => void {
    this.#delegatedListeners.add(listener);
    return () => this.#delegatedListeners.delete(listener);
  }

  /** Stops the connections, as when the process ends; the storage keeps the pairing. */
  close() {
    this.#shutdown(closed());
  }

  // The wallet no longer knows the session: the application opens a new one (REMOTE §6.2).
  #forgetIfUnknown(delegateId: string, r: Response): unknown {
    try {
      return result(r);
    } catch (e) {
      if (e instanceof PwcError && e.code === "UNAUTHENTICATED") {
        delete this.#record.delegates[delegateId];
      }
      throw e;
    }
  }

  #connect(urls: string[]): RelayConnection[] {
    return urls.map((url) => new RelayConnection(url, this.#key));
  }

  #call(
    method: string,
    params: unknown,
    apply: Pending["apply"],
    deadline = Date.now() + RESPONSE_WINDOW,
    unpair = false,
  ): Promise<unknown> {
    if (this.#closed) {
      return Promise.reject(closed());
    }
    if (!isObject(params)) {
      return Promise.reject(new ClientError("invalid_argument", "params must be an object"));
    }
    // New across restarts, so that a late response cannot answer a later request.
    const id = toHex(randomBytes(16));
    const message = encoder.encode(JSON.stringify({ jsonrpc: "2.0", id, method, params }));
    if (message.length > this.#record.paired.max_message_bytes) {
      return Promise.reject(new ClientError("invalid_argument", "the request exceeds the wallet's max_message_bytes"));
    }
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        // The wallet may still acknowledge an unpairing: it is then deleted here too.
        if (!unpair) {
          this.#waiting.delete(id);
        }
        reject(unavailable());
      }, deadline - Date.now());
      this.#waiting.set(id, { apply, resolve, reject, timer, unpair });
      void this.#listening.ready.then(() => {
        if (this.#closed || !this.#waiting.has(id)) {
          return;
        }
        const events = split(message).map((p) => this.#key.seal(this.#record.provider_key, p));
        for (const c of this.#publish) {
          for (const e of events) {
            c.send(e, deadline);
          }
        }
      });
    });
  }

  async #updateRelays(relays: string[]) {
    const urls = relayList(relays);
    if (this.#closed) {
      throw closed();
    }
    const deadline = Date.now() + RESPONSE_WINDOW;
    const candidate = new Listening(urls, this.#key);
    candidate.onEvent = (e) => this.#received(e);
    let timer: ReturnType<typeof setTimeout> | undefined;
    try {
      await Promise.race([
        candidate.ready,
        new Promise((_, reject) => (timer = setTimeout(() => reject(unavailable()), RESPONSE_WINDOW))),
      ]);
      if (this.#closed) {
        throw closed();
      }
      // The wallet can switch before its acknowledgement arrives.
      this.#record.pending_relays = urls;
      await this.#save();
    } catch (e) {
      candidate.close();
      throw e;
    } finally {
      clearTimeout(timer);
    }
    this.#candidate?.close();
    this.#candidate = candidate;
    await this.#call(
      "remote.updateRelays",
      { relays: urls },
      (r) => {
        this.#candidate = undefined;
        delete this.#record.pending_relays;
        if ("error" in r || !isObject(r.result) || Object.keys(r.result).length > 0) {
          candidate.close();
          result(r);
          throw new ClientError("invalid_response", "remote.updateRelays did not return {}");
        }
        this.#listening.close();
        this.#listening = candidate;
        this.#record.client_relays = urls;
        return undefined;
      },
      deadline,
    );
  }

  #received(e: unknown) {
    if (this.#closed) {
      return;
    }
    const v = this.#inbox.accept(e, this.#record.provider_key);
    if (!isObject(v) || v.jsonrpc !== "2.0") {
      return;
    }
    this.#chain = this.#chain.then(() => this.#handle(v)).catch((error) => this.#shutdown(error));
  }

  async #handle(v: Record<string, unknown>) {
    if (this.#closed) {
      return;
    }
    if ("id" in v) {
      if ("method" in v || "result" in v === "error" in v) {
        return;
      }
      const pending = typeof v.id === "string" ? this.#waiting.get(v.id) : undefined;
      if (!pending) {
        return;
      }
      this.#waiting.delete(v.id as string);
      clearTimeout(pending.timer);
      if (pending.unpair && isObject(v.result) && v.result.unpaired === true) {
        try {
          await this.#forget();
          pending.resolve(undefined);
        } catch (e) {
          pending.reject(e);
        }
        return;
      }
      let settle: () => void;
      try {
        const value = pending.apply(v);
        settle = () => pending.resolve(value);
      } catch (e) {
        settle = () => pending.reject(e);
      }
      try {
        await this.#save();
      } catch (e) {
        pending.reject(e);
        throw e;
      }
      settle();
      return;
    }
    const params = v.params;
    let event: PwcEvent | undefined;
    let delegated: [string, PwcEvent] | undefined;
    if (v.method === "remote.relaysChanged" && isObject(params)) {
      try {
        const urls = relayList(params.relays);
        for (const c of this.#publish) {
          c.close();
        }
        this.#publish = this.#connect(urls);
        this.#record.paired.relays = urls;
      } catch {
        // A list with a relay URL that is not allowed is ignored (REMOTE §5.2).
      }
    } else if (v.method === "pwc.event" && isEvent(params)) {
      if (
        params.event_type === "session.expired" &&
        isObject(params.payload) &&
        params.payload.session_id === this.sessionId
      ) {
        // The wallet has ended the pairing: the event is delivered even if the storage fails.
        try {
          await this.#forget();
        } finally {
          this.#emit(this.#listeners, params);
        }
        return;
      }
      event = params;
    } else if (v.method === "remote.delegatedEvent" && isObject(params) && isEvent(params.event)) {
      const id = params.delegate_id;
      const d = typeof id === "string" ? this.#record.delegates[id] : undefined;
      if (!d) {
        return;
      }
      const e = params.event;
      // session.expired precedes the end of a delegated session.
      if (e.event_type === "session.expired" && isObject(e.payload) && e.payload.session_id === d.session_id) {
        delete this.#record.delegates[id as string];
      }
      delegated = [id as string, e];
    }
    await this.#save();
    if (event) {
      this.#emit(this.#listeners, event);
    }
    if (delegated) {
      this.#emit(this.#delegatedListeners, ...delegated);
    }
  }

  #emit<A extends unknown[]>(listeners: Set<(...args: A) => void>, ...args: A) {
    for (const listener of listeners) {
      try {
        listener(...args);
      } catch (error) {
        // Reported as a listener's exception is reported by EventTarget, without stopping the pairing.
        void Promise.reject(error);
      }
    }
  }

  #save(): Promise<void> {
    this.#record.seen = this.#inbox.seen();
    return saveRecord(this.#storage, "pairing", this.id, this.#record);
  }

  async #forget() {
    this.#shutdown(closed());
    await deleteRecord(this.#storage, "pairing", this.id);
  }

  #shutdown(error: unknown) {
    if (this.#closed) {
      return;
    }
    this.#closed = true;
    this.#listening.close();
    this.#candidate?.close();
    for (const c of this.#publish) {
      c.close();
    }
    for (const pending of this.#waiting.values()) {
      clearTimeout(pending.timer);
      pending.reject(error);
    }
    this.#waiting.clear();
  }
}

for (const [name, method] of Object.entries(CORE_METHODS)) {
  Object.defineProperty(Pairing.prototype, name, {
    value(this: Pairing, params: Record<string, unknown> = {}) {
      return this.request(method, params);
    },
  });
}
