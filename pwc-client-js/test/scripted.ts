// Relays and a Provider scripted in the tests, and a storage in memory.
import type { TestContext } from "node:test";

import { fromHex, newSecretKey, sas, type NostrEvent } from "../src/crypto.ts";
import type { Storage } from "../src/storage.ts";
import { Inbox, split, TransportKey } from "../src/wire.ts";
import { fakeSockets, type FakeSocket } from "./fake-socket.ts";

export const CLIENT_RELAY = "wss://client.example";
export const PROVIDER_RELAY = "wss://provider.example";

/** Waits, without timers, until `condition` holds. */
export async function until(condition: () => boolean, what = "the condition") {
  for (let i = 0; i < 20_000; i++) {
    if (condition()) {
      return;
    }
    await new Promise((resolve) => setImmediate(resolve));
  }
  throw new Error(`waited in vain for ${what}`);
}

type Subscription = { url: string; key: string; deliver(e: NostrEvent): void; live(): boolean };

/** Relays that open each connection at once, accept every event and forward it to the subscriptions for its `p` key. */
export class Network {
  readonly sockets: FakeSocket[];
  /** Every event published, with its relay. */
  readonly log: { url: string; event: NostrEvent }[] = [];
  readonly #subscriptions: Subscription[] = [];

  constructor(t: TestContext) {
    this.sockets = fakeSockets(t, (s) => {
      s.onsend = (m) => this.#fromClient(s, m);
      queueMicrotask(() => !s.closed && s.open());
    });
  }

  #fromClient(s: FakeSocket, m: any[]) {
    if (m[0] === "REQ") {
      this.#subscriptions.push({
        url: s.url,
        key: m[2]["#p"][0],
        deliver: (e) => s.deliver(["EVENT", m[1], e]),
        live: () => !s.closed && s.readyState === 1,
      });
      queueMicrotask(() => s.deliver(["EOSE", m[1]]));
    } else if (m[0] === "EVENT") {
      queueMicrotask(() => {
        s.deliver(["OK", m[1].id, true, ""]);
        this.publish(s.url, m[1]);
      });
    }
  }

  publish(url: string, event: NostrEvent) {
    this.log.push({ url, event });
    for (const s of this.#subscriptions) {
      if (s.url === url && s.key === event.tags[0]?.[1] && s.live()) {
        s.deliver(event);
      }
    }
  }

  subscribe(url: string, key: string, deliver: (e: NostrEvent) => void) {
    this.#subscriptions.push({ url, key, deliver, live: () => true });
  }

  subscribed(url: string, key: string): boolean {
    return this.#subscriptions.some((s) => s.url === url && s.key === key && s.live());
  }

  /** The relays the events of `key` were published to, in order. */
  publishedBy(key: string): string[] {
    return this.log.filter((e) => e.event.pubkey === key).map((e) => e.url);
  }
}

export type Answer = { result: unknown } | { error: unknown } | undefined;

export function pwcEvent(type: string, payload: object = {}, id = `event-${Math.random()}`) {
  return { event_id: id, event_type: type, occurred_at: "2026-12-08T00:00:00Z", payload };
}

/** A Provider that answers each request with `answer`. */
export class ScriptedProvider {
  readonly key = new TransportKey(newSecretKey());
  readonly inbox = new Inbox(this.key);
  readonly net: Network;
  relays: string[];
  client = "";
  clientRelays: string[] = [];
  requests: any[] = [];
  /** The events this Provider published to the Client, in order. */
  sent: NostrEvent[] = [];
  answer: (request: any) => Answer = () => ({ result: {} });

  constructor(net: Network, relays = [PROVIDER_RELAY]) {
    this.net = net;
    this.relays = relays;
    for (const url of relays) {
      this.listen(url);
    }
  }

  listen(url: string) {
    this.net.subscribe(url, this.key.publicKey, (e) => this.#receive(e));
  }

  /** Answers the pairing URI with `remote.paired`; `params` replace its parameters. */
  pair(uri: string, params: object = {}) {
    const [key, query] = uri.slice("pwc-remote://".length).split("?") as [string, string];
    const q = new URLSearchParams(query);
    this.client = key;
    this.clientRelays = q.getAll("relay");
    this.notify("remote.paired", {
      secret: q.get("secret"),
      client_id: "client-1",
      session_id: "session-1",
      pwc_version: "0.2.1",
      provider_id: "scripted",
      provider: { name: "Scripted wallet", version: "1.0" },
      relays: this.relays,
      max_message_bytes: 1048576,
      ...params,
    });
  }

  sas(uri: string): string {
    const q = new URLSearchParams(uri.split("?")[1]);
    return sas(fromHex(this.client), fromHex(this.key.publicKey), fromHex(q.get("secret")!));
  }

  send(message: object) {
    for (const plaintext of split(new TextEncoder().encode(JSON.stringify(message)))) {
      const event = this.key.seal(this.client, plaintext);
      this.sent.push(event);
      for (const url of this.clientRelays) {
        this.net.publish(url, event);
      }
    }
  }

  notify(method: string, params: object) {
    this.send({ jsonrpc: "2.0", method, params });
  }

  #receive(e: NostrEvent) {
    const v: any = this.inbox.accept(e, this.client || undefined);
    if (v === undefined) {
      return;
    }
    this.requests.push(v);
    const a = this.answer(v);
    if (a) {
      this.send({ jsonrpc: "2.0", id: v.id, ...a });
    }
  }
}

/** A storage in memory that logs each change and fails where `fail` says. */
export class MemoryStorage implements Storage {
  readonly data = new Map<string, string>();
  readonly log: string[] = [];
  fail: ((op: string, key: string) => boolean) | undefined;

  async get(key: string) {
    this.#check("get", key);
    return this.data.get(key);
  }

  async set(key: string, value: string) {
    this.#check("set", key);
    this.log.push(`set ${key}`);
    this.data.set(key, value);
  }

  async delete(key: string) {
    this.#check("delete", key);
    this.log.push(`delete ${key}`);
    this.data.delete(key);
  }

  #check(op: string, key: string) {
    if (this.fail?.(op, key)) {
      throw new Error(`the storage refused to ${op} ${key}`);
    }
  }

  record(kind: string, id: string): any {
    const text = this.data.get(`pwc/${kind}/${id}`);
    return text === undefined ? undefined : JSON.parse(text);
  }

  /** The record keys kept, without the index. */
  records(): string[] {
    return [...this.data.keys()].filter((k) => k !== "pwc/index");
  }
}
