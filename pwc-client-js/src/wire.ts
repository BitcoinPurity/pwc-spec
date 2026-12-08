// Events of REMOTE §5.1, their checks (§5.4, §5.5) and the parts of large messages (§5.6).
import {
  concat,
  conversationKey,
  decrypt,
  encrypt,
  fromBase64,
  isHex,
  publicKey,
  randomBytes,
  signEvent,
  toBase64,
  toHex,
  verifyEvent,
  type NostrEvent,
} from "./crypto.ts";

export const KIND = 27180;

const WHOLE = 8192;
const SLICE = 6000;
const LIMIT = 16_777_216;
// Also bound what sparse messages of one-byte slices hold.
const MAX_PARTIAL_MESSAGES = 128;
const MAX_HELD_SLICES = 65_536;
const PART_TTL = 120_000;
const REPLAY_TTL = 600_000;
const CLOCK_SKEW = 300;

const encoder = new TextEncoder();
const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

export function isObject(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

/** A `Text` of the Core: 1 to 256 characters, no control characters. */
export function isText(v: unknown): v is string {
  return typeof v === "string" && [...v].length >= 1 && [...v].length <= 256 && !/[\u0000-\u001f\u007f-\u009f]/.test(v);
}

/** An `Id` of the Core. */
export function isId(v: unknown): v is string {
  return typeof v === "string" && /^[A-Za-z0-9._~:-]{1,128}$/.test(v);
}

function parse(bytes: Uint8Array): unknown {
  try {
    return JSON.parse(decoder.decode(bytes));
  } catch {
    return undefined;
  }
}

/** A transport key of one pairing (REMOTE §3). */
export class TransportKey {
  readonly secretKey: Uint8Array;
  readonly publicKey: string;
  #peer = "";
  #conversation: Uint8Array = new Uint8Array(0);

  constructor(secretKey: Uint8Array) {
    this.secretKey = secretKey;
    this.publicKey = publicKey(secretKey);
  }

  conversation(peer: string): Uint8Array {
    if (peer !== this.#peer) {
      this.#conversation = conversationKey(this.secretKey, peer);
      this.#peer = peer;
    }
    return this.#conversation;
  }

  seal(peer: string, plaintext: Uint8Array): NostrEvent {
    return signEvent(this.secretKey, KIND, [["p", peer]], encrypt(plaintext, this.conversation(peer)));
  }
}

/** The plaintexts of one message: the message itself, or its parts above 8192 bytes. */
export function split(message: Uint8Array): Uint8Array[] {
  if (message.length <= WHOLE) {
    return [message];
  }
  const id = toHex(randomBytes(16));
  const count = Math.ceil(message.length / SLICE);
  return Array.from({ length: count }, (_, index) => {
    const data = toBase64(message.subarray(index * SLICE, (index + 1) * SLICE));
    return encoder.encode(JSON.stringify({ pwc_part: { message_id: id, index, count, data } }));
  });
}

type Partial = { started: number; count: number; bytes: number; slices: Map<number, Uint8Array> };

const isIndex = (n: unknown): n is number => Number.isInteger(n) && (n as number) >= 0 && (n as number) <= 0xffffffff;

/** The messages that events to one transport key carry. */
export class Inbox {
  readonly #key: TransportKey;
  // Event id → when it may be forgotten, in milliseconds.
  readonly #seen = new Map<string, number>();
  readonly #parts = new Map<string, Partial>();
  #held = 0;
  #slices = 0;

  constructor(key: TransportKey, seen: [number, string][] = []) {
    this.#key = key;
    for (const [until, id] of seen) {
      this.#seen.set(id, until);
    }
  }

  /** Bytes held in incomplete messages. */
  get held(): number {
    return this.#held;
  }

  /** The ids of the events accepted in the last 600 seconds, with when each may be forgotten. */
  seen(now = Date.now()): [number, string][] {
    this.#expire(now);
    return Array.from(this.#seen, ([id, until]) => [until, id]);
  }

  /** The message of an event from `peer`, or from any key before it is pinned; undefined if dropped or incomplete. */
  accept(event: unknown, peer: string | undefined, now = Date.now()): unknown {
    this.#expire(now);
    if (!isObject(event)) {
      return undefined;
    }
    const e = event as NostrEvent;
    const tag = Array.isArray(e.tags) && e.tags.length === 1 ? e.tags[0] : undefined;
    if (
      (peer !== undefined && e.pubkey !== peer) ||
      e.kind !== KIND ||
      !Array.isArray(tag) ||
      tag.length !== 2 ||
      tag[0] !== "p" ||
      tag[1] !== this.#key.publicKey ||
      typeof e.created_at !== "number" ||
      Math.abs(Math.floor(now / 1000) - e.created_at) > CLOCK_SKEW ||
      this.#seen.has(e.id) ||
      !verifyEvent(e)
    ) {
      return undefined;
    }
    let plaintext: Uint8Array;
    try {
      plaintext = decrypt(e.content, this.#key.conversation(e.pubkey));
    } catch {
      return undefined;
    }
    this.#seen.set(e.id, now + REPLAY_TTL);
    return this.receive(e.pubkey, plaintext, now);
  }

  /** The message of an authenticated plaintext from `sender`. */
  receive(sender: string, plaintext: Uint8Array, now = Date.now()): unknown {
    this.#expire(now);
    const v = parse(plaintext);
    if (!isObject(v)) {
      return undefined;
    }
    if (!("pwc_part" in v)) {
      return plaintext.length <= WHOLE ? v : undefined;
    }
    return Object.keys(v).length === 1 ? this.#add(sender, v.pwc_part, now) : undefined;
  }

  #add(sender: string, part: unknown, now: number): unknown {
    if (!isObject(part) || Object.keys(part).sort().join() !== "count,data,index,message_id") {
      return undefined;
    }
    const { message_id, index, count, data } = part;
    if (
      !isHex(message_id, 16) ||
      !isIndex(index) ||
      !isIndex(count) ||
      count < 2 ||
      index >= count ||
      count > LIMIT ||
      typeof data !== "string" ||
      data.length > 8000
    ) {
      return undefined;
    }
    let bytes: Uint8Array;
    try {
      bytes = fromBase64(data);
    } catch {
      return undefined;
    }
    if (bytes.length === 0 || bytes.length > SLICE) {
      return undefined;
    }
    const key = `${sender} ${message_id}`;
    const known = this.#parts.get(key);
    if (known && (known.count !== count || known.slices.has(index))) {
      return undefined;
    }
    if (!known && this.#parts.size >= MAX_PARTIAL_MESSAGES) {
      return undefined;
    }
    if (this.#held + bytes.length > LIMIT || this.#slices >= MAX_HELD_SLICES) {
      if (known) {
        this.#drop(key, known);
      }
      return undefined;
    }
    const m = known ?? { started: now, count, bytes: 0, slices: new Map<number, Uint8Array>() };
    this.#parts.set(key, m);
    m.slices.set(index, bytes);
    m.bytes += bytes.length;
    this.#held += bytes.length;
    this.#slices += 1;
    if (m.slices.size !== count) {
      return undefined;
    }
    this.#drop(key, m);
    return parse(concat(...Array.from({ length: count }, (_, i) => m.slices.get(i)!)));
  }

  #drop(key: string, m: Partial) {
    this.#parts.delete(key);
    this.#held -= m.bytes;
    this.#slices -= m.slices.size;
  }

  #expire(now: number) {
    for (const [key, m] of this.#parts) {
      if (now - m.started >= PART_TTL) {
        this.#drop(key, m);
      }
    }
    for (const [id, until] of this.#seen) {
      if (until <= now) {
        this.#seen.delete(id);
      }
    }
  }
}
