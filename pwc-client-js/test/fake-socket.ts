import type { TestContext } from "node:test";

/** A WebSocket whose relay side the test scripts. */
export class FakeSocket {
  url: string;
  readyState = 0;
  sent: any[] = [];
  closed = false;
  onopen: ((ev: unknown) => void) | null = null;
  onmessage: ((ev: { data: unknown }) => void) | null = null;
  onclose: ((ev: unknown) => void) | null = null;
  onerror: ((ev: unknown) => void) | null = null;
  /** Called with each message the client sends. */
  onsend: ((message: any) => void) | null = null;

  constructor(url: string) {
    this.url = url;
  }

  send(text: string) {
    if (this.readyState !== 1) {
      throw new Error("not open");
    }
    this.sent.push(JSON.parse(text));
    this.onsend?.(this.sent.at(-1));
  }

  close() {
    this.closed = true;
    this.readyState = 3;
  }

  open() {
    this.readyState = 1;
    this.onopen?.({});
  }

  deliver(message: unknown) {
    this.onmessage?.({ data: JSON.stringify(message) });
  }

  drop() {
    this.readyState = 3;
    this.onclose?.({});
  }
}

/** Replaces the global WebSocket for one test; returns the sockets in the order they are made. */
export function fakeSockets(t: TestContext, made?: (s: FakeSocket) => void): FakeSocket[] {
  const sockets: FakeSocket[] = [];
  const original = globalThis.WebSocket;
  globalThis.WebSocket = class extends FakeSocket {
    constructor(url: string) {
      super(url);
      sockets.push(this);
      made?.(this);
    }
  } as unknown as typeof WebSocket;
  t.after(() => {
    globalThis.WebSocket = original;
  });
  return sockets;
}
