// The Client side of pairing (REMOTE §4): the URI, the wallet's answer, the SAS and the User's comparison.
import { fromHex, newSecretKey, publicKey, randomBytes, sas, toHex, type NostrEvent } from "./crypto.ts";
import { ClientError, PwcError, unavailable } from "./errors.ts";
import { Pairing, type Paired, type PairingRecord } from "./pairing.ts";
import { Listening } from "./relay.ts";
import { deleteRecord, promoteRecord, saveRecord, type Storage } from "./storage.ts";
import { pairingUri, relayList } from "./uri.ts";
import { Inbox, isId, isObject, isText, TransportKey } from "./wire.ts";

const PAIR_WINDOW = 600_000;
const READY_WINDOW = 30_000;

export type InvitationOptions = {
  /** The name the wallet shows, marked as unverified. */
  name: string;
  /** The relays this Client listens on. */
  relays: string[];
  /** Asks to act on behalf of websites (REMOTE §4.6). */
  delegator?: boolean;
};

type Answer = { provider_key: string; paired: Paired; seen: [number, string][] };

export type InvitationRecord = {
  secret_key: string;
  secret: string;
  name: string;
  relays: string[];
  delegator: boolean;
  expires: number;
  answer?: Answer;
};

// `delegator` counts only for an invitation that asked for it.
function paired(params: Record<string, unknown>, delegator: boolean): Paired | undefined {
  const { client_id, session_id, pwc_version, provider_id, provider, max_message_bytes } = params;
  if (
    !isId(client_id) ||
    !isId(session_id) ||
    typeof provider_id !== "string" ||
    !/^[a-z0-9-]{1,32}$/.test(provider_id) ||
    !isObject(provider) ||
    !isText(provider.name) ||
    !isText(provider.version) ||
    pwc_version !== "0.2.1" ||
    !Number.isSafeInteger(max_message_bytes) ||
    (max_message_bytes as number) < 1_048_576
  ) {
    return undefined;
  }
  let relays: string[];
  try {
    relays = relayList(params.relays);
  } catch {
    return undefined;
  }
  return {
    client_id,
    session_id,
    pwc_version,
    provider_id,
    provider: { name: provider.name, version: provider.version },
    relays,
    max_message_bytes: max_message_bytes as number,
    ...(delegator && params.delegator === true ? { delegator: true as const } : {}),
  };
}

/** The SAS to compare with the wallet's (REMOTE §4.4). */
export class Comparison {
  readonly sas: string;
  readonly #confirm: (matches: boolean) => Promise<Pairing>;

  constructor(sas: string, confirm: (matches: boolean) => Promise<Pairing>) {
    this.sas = sas;
    this.#confirm = confirm;
  }

  /** With true, saves the pairing and gives it; with false, discards it and fails with `sas_mismatch`. */
  confirm(matches: boolean): Promise<Pairing> {
    return this.#confirm(matches);
  }
}

/** An invitation to pair, valid for 10 minutes. Made by `Invitation.start` or `resume`. */
export class Invitation {
  /** The Client's transport public key, which also names the invitation in the storage. */
  readonly id: string;
  readonly uri: string;
  readonly #storage: Storage;
  readonly #record: InvitationRecord;
  readonly #key: TransportKey;
  readonly #inbox: Inbox;
  readonly #listening: Listening;
  readonly #outcome: Promise<Comparison>;
  #settle: { resolve(c: Comparison): void; reject(e: unknown): void } | undefined;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #closed = false;

  /** Saves the invitation and listens on its relays; then the URI can be shown. */
  static async start(storage: Storage, options: InvitationOptions): Promise<Invitation> {
    if (!isText(options.name)) {
      throw new ClientError("invalid_argument", "the name must have 1 to 256 characters and no control characters");
    }
    const relays = relayList(options.relays);
    const secretKey = newSecretKey();
    const id = publicKey(secretKey);
    const record: InvitationRecord = {
      secret_key: toHex(secretKey),
      secret: toHex(randomBytes(16)),
      name: options.name,
      relays,
      delegator: options.delegator === true,
      expires: Date.now() + PAIR_WINDOW,
    };
    await saveRecord(storage, "invitation", id, record);
    const invitation = new Invitation(storage, id, record);
    let timer: ReturnType<typeof setTimeout> | undefined;
    try {
      await Promise.race([
        invitation.#listening.ready,
        new Promise((_, reject) => (timer = setTimeout(() => reject(unavailable()), READY_WINDOW))),
      ]);
    } catch (e) {
      invitation.close();
      await deleteRecord(storage, "invitation", id);
      throw e;
    } finally {
      clearTimeout(timer);
    }
    return invitation;
  }

  constructor(storage: Storage, id: string, record: InvitationRecord) {
    this.id = id;
    this.uri = pairingUri(id, record.secret, record.relays, record.name, record.delegator);
    this.#storage = storage;
    this.#record = record;
    this.#key = new TransportKey(fromHex(record.secret_key));
    this.#inbox = new Inbox(this.#key, record.answer?.seen);
    this.#listening = new Listening(record.relays, this.#key);
    this.#outcome = new Promise((resolve, reject) => (this.#settle = { resolve, reject }));
    this.#outcome.catch(() => undefined);
    if (record.answer) {
      this.#answered(record.answer);
    } else {
      this.#listening.onEvent = (e) => this.#received(e);
      this.#timer = setTimeout(
        () => this.#end(new ClientError("timeout", "The wallet did not answer within 10 minutes.")),
        record.expires - Date.now(),
      );
    }
  }

  /** The wallet's answer: the SAS to compare, `USER_REJECTED`, `not_delegator` or `timeout`. */
  answer(): Promise<Comparison> {
    return this.#outcome;
  }

  /** Stops listening, as when the process ends; the storage keeps the invitation. */
  close() {
    this.#closed = true;
    clearTimeout(this.#timer);
    this.#listening.close();
    this.#settle?.reject(new ClientError("closed", "The invitation was closed."));
    this.#settle = undefined;
  }

  #received(e: unknown) {
    if (!this.#settle) {
      return;
    }
    // Any key may answer: the secret decides, and the first remote.paired with it is pinned (REMOTE §4.3).
    const v = this.#inbox.accept(e, undefined);
    if (
      !isObject(v) ||
      v.jsonrpc !== "2.0" ||
      "id" in v ||
      !isObject(v.params) ||
      v.params.secret !== this.#record.secret ||
      Date.now() >= this.#record.expires
    ) {
      return;
    }
    if (v.method === "remote.pairingRejected") {
      void this.#end(new PwcError("USER_REJECTED", "The wallet refused the pairing."));
      return;
    }
    const p = v.method === "remote.paired" ? paired(v.params, this.#record.delegator) : undefined;
    if (!p) {
      return;
    }
    const answer = { provider_key: (e as NostrEvent).pubkey, paired: p, seen: this.#inbox.seen() };
    const settle = this.#settle;
    this.#settle = undefined;
    clearTimeout(this.#timer);
    if (this.#record.delegator && p.delegator !== true) {
      void this.#notDelegator(answer, settle);
      return;
    }
    this.#record.answer = answer;
    saveRecord(this.#storage, "invitation", this.id, this.#record).then(
      () => {
        this.#settle = settle;
        this.#answered(answer);
      },
      (error) => {
        this.close();
        settle.reject(error);
      },
    );
  }

  #answered(answer: Answer) {
    const s = sas(fromHex(this.id), fromHex(answer.provider_key), fromHex(this.#record.secret));
    this.#settle?.resolve(new Comparison(s, (matches) => this.#confirm(matches)));
  }

  #pairingRecord(answer: Answer): PairingRecord {
    return {
      secret_key: this.#record.secret_key,
      provider_key: answer.provider_key,
      paired: answer.paired,
      client_relays: this.#record.relays,
      seen: this.#inbox.seen(),
      delegates: {},
    };
  }

  async #confirm(matches: boolean): Promise<Pairing> {
    if (this.#closed) {
      throw new ClientError("closed", "The invitation was closed.");
    }
    if (!matches) {
      this.close();
      await deleteRecord(this.#storage, "invitation", this.id);
      throw new ClientError("sas_mismatch", "The codes differ: remove the pairing from the wallet.");
    }
    const record = this.#pairingRecord(this.#record.answer!);
    try {
      await promoteRecord(this.#storage, this.id, record);
    } catch (e) {
      this.close();
      throw e;
    }
    this.#closed = true;
    return new Pairing(this.#storage, this.id, record, this.#inbox, this.#listening);
  }

  // A delegator invitation that the wallet paired as an ordinary Client: unpaired, and nothing kept (REMOTE §4.6).
  async #notDelegator(answer: Answer, settle: { reject(e: unknown): void }) {
    try {
      this.#closed = true;
      await deleteRecord(this.#storage, "invitation", this.id);
      const pairing = new Pairing(this.#storage, this.id, this.#pairingRecord(answer), this.#inbox, this.#listening);
      await pairing.unpair().catch(() => undefined);
      pairing.close();
      settle.reject(new ClientError("not_delegator", "The wallet does not accept pairings that act for websites."));
    } catch (e) {
      settle.reject(e);
    }
  }

  async #end(error: unknown) {
    const settle = this.#settle;
    this.#settle = undefined;
    this.close();
    try {
      await deleteRecord(this.#storage, "invitation", this.id);
      settle?.reject(error);
    } catch (e) {
      settle?.reject(e);
    }
  }
}
