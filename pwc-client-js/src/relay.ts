// One WebSocket connection to a relay (NIP-01) for one pairing, as pwc-relay keeps it: it publishes the pairing's
// events and, with a listener, subscribes for events to the pairing's transport key.
import { signEvent, type NostrEvent } from "./crypto.ts";
import { KIND, type TransportKey } from "./wire.ts";

const CONNECT_TIMEOUT = 10_000;
const FIRST_RETRY = 1_000;
const MAX_RETRY = 60_000;
/** How long the relay's answer to an event is awaited before the next event is sent. */
const ANSWER_TIMEOUT = 2_000;
/** After a refusal as rate-limited nothing is sent for this long, and twice as long after the next. */
const FIRST_PAUSE = 30_000;
/** How often an event refused as rate-limited is sent again. */
const RESENDS = 2;
/** The last events sent, kept until the relay answers them and to send again after NIP-42 authentication. */
const KEPT_EVENTS = 32;

export type Listener = {
  /** An event the relay delivered, not yet checked. */
  event(e: unknown): void;
  /** The relay has the subscription (EOSE). */
  ready(): void;
};

type Outgoing = { event: NostrEvent; deadline: number };
type Sent = Outgoing & { answered: boolean; refusals: number; waiting: boolean };

export class RelayConnection {
  readonly url: string;
  readonly #key: TransportKey;
  readonly #listener: Listener | undefined;
  readonly #queue: Outgoing[] = [];
  #socket: WebSocket | undefined;
  #open = false;
  #retry = FIRST_RETRY;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #closed = false;
  // State of one connection.
  #kept: Sent[] = [];
  #awaited: { id: string; timer: ReturnType<typeof setTimeout> } | undefined;
  #paused: ReturnType<typeof setTimeout> | undefined;
  #authenticated = false;
  #refused: string[] = [];
  #repeated = new Set<string>();

  constructor(url: string, key: TransportKey, listener?: Listener) {
    this.url = url;
    this.#key = key;
    this.#listener = listener;
    this.#connect();
  }

  /** Publishes `event` unless `deadline` (milliseconds) passes first. */
  send(event: NostrEvent, deadline: number) {
    this.#queue.push({ event, deadline });
    this.#pump();
  }

  close() {
    this.#closed = true;
    this.#disconnect();
    clearTimeout(this.#timer);
    this.#queue.length = 0;
  }

  #connect() {
    const socket = new WebSocket(this.url);
    this.#socket = socket;
    this.#timer = setTimeout(() => this.#lost(), CONNECT_TIMEOUT);
    socket.onopen = () => {
      clearTimeout(this.#timer);
      this.#open = true;
      this.#retry = FIRST_RETRY;
      if (this.#listener) {
        this.#subscribe();
      }
      this.#pump();
    };
    socket.onmessage = (m) => this.#message(m.data);
    socket.onclose = () => this.#lost();
    socket.onerror = () => this.#lost();
  }

  #disconnect() {
    const socket = this.#socket;
    if (socket) {
      socket.onopen = socket.onmessage = socket.onclose = socket.onerror = null;
      socket.close();
    }
    this.#socket = undefined;
    this.#open = false;
    clearTimeout(this.#awaited?.timer);
    clearTimeout(this.#paused);
    this.#kept = [];
    this.#awaited = undefined;
    this.#paused = undefined;
    this.#authenticated = false;
    this.#refused = [];
    this.#repeated = new Set();
  }

  #lost() {
    if (this.#closed || !this.#socket) {
      return;
    }
    this.#disconnect();
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => this.#connect(), this.#retry);
    this.#retry = Math.min(this.#retry * 2, MAX_RETRY);
  }

  #write(message: unknown): boolean {
    try {
      this.#socket!.send(JSON.stringify(message));
      return true;
    } catch {
      this.#lost();
      return false;
    }
  }

  #subscribe(): boolean {
    return this.#write(["REQ", "pwc", { kinds: [KIND], "#p": [this.#key.publicKey] }]);
  }

  #pump() {
    while (this.#open && !this.#paused && !this.#awaited) {
      let sent = this.#kept.find((s) => s.waiting);
      if (!sent) {
        const next = this.#queue.shift();
        if (!next) {
          return;
        }
        if (this.#kept.length === KEPT_EVENTS) {
          this.#kept.splice(Math.max(this.#kept.findIndex((s) => s.answered), 0), 1);
        }
        sent = { ...next, answered: false, refusals: 0, waiting: true };
        this.#kept.push(sent);
      }
      sent.waiting = false;
      if (Date.now() >= sent.deadline) {
        sent.answered = true;
        continue;
      }
      if (!this.#write(["EVENT", sent.event])) {
        return;
      }
      const id = sent.event.id;
      const timer = setTimeout(() => {
        this.#awaited = undefined;
        this.#pump();
      }, ANSWER_TIMEOUT);
      this.#awaited = { id, timer };
    }
  }

  #answered(id: string) {
    if (this.#awaited?.id === id) {
      clearTimeout(this.#awaited.timer);
      this.#awaited = undefined;
    }
  }

  #message(data: unknown) {
    let m: unknown;
    try {
      m = JSON.parse(String(data));
    } catch {
      return;
    }
    if (!Array.isArray(m)) {
      return;
    }
    const [type, a, b, c] = m;
    if (type === "EVENT" && m.length === 3 && a === "pwc") {
      this.#listener?.event(b);
    } else if (type === "EOSE" && m.length === 2 && a === "pwc") {
      this.#listener?.ready();
    } else if (type === "AUTH" && m.length === 2 && typeof a === "string") {
      const auth = signEvent(this.#key.secretKey, 22242, [["relay", this.url], ["challenge", a]], "");
      if (!this.#write(["AUTH", auth]) || (this.#listener && !this.#subscribe())) {
        return;
      }
      this.#authenticated = true;
      this.#again(this.#refused.splice(0));
    } else if (type === "OK" && typeof a === "string" && typeof b === "boolean") {
      const reason = typeof c === "string" ? c : "";
      if (!b && reason.startsWith("auth-required")) {
        if (this.#authenticated) {
          this.#again([a]);
        } else {
          this.#refused.push(a);
        }
        return;
      }
      const limited = this.#kept.filter((s) => s.event.id === a && s.refusals < RESENDS);
      if (!b && reason.startsWith("rate-limited") && limited.length > 0) {
        this.#answered(a);
        const now = Date.now();
        let until = 0;
        for (const s of limited) {
          until = Math.max(until, now + FIRST_PAUSE * 2 ** s.refusals);
          s.refusals += 1;
          s.waiting = true;
        }
        clearTimeout(this.#paused);
        this.#paused = setTimeout(() => {
          this.#paused = undefined;
          this.#pump();
        }, until - now);
        return;
      }
      this.#answered(a);
      const sent = this.#kept.find((s) => s.event.id === a);
      if (sent) {
        sent.answered = true;
      }
      this.#pump();
    }
  }

  #again(ids: string[]) {
    for (const id of ids) {
      const sent = this.#kept.find((s) => s.event.id === id);
      if (sent && Date.now() < sent.deadline && !this.#repeated.has(id)) {
        this.#repeated.add(id);
        if (!this.#write(["EVENT", sent.event])) {
          return;
        }
      }
    }
  }
}

/** The connections that listen on a relay list; `ready` once one relay has the subscription. */
export class Listening {
  readonly connections: RelayConnection[];
  readonly ready: Promise<void>;
  onEvent: (e: unknown) => void = () => {};

  constructor(urls: string[], key: TransportKey) {
    let ready = () => {};
    this.ready = new Promise((resolve) => (ready = resolve));
    this.connections = urls.map((url) => new RelayConnection(url, key, { event: (e) => this.onEvent(e), ready }));
  }

  close() {
    for (const c of this.connections) {
      c.close();
    }
  }
}
