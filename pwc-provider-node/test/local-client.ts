// A LOCAL Client for tests: JSON-RPC over the Unix socket or the Windows pipe, with events kept aside.
import assert from "node:assert/strict";
import { createHmac } from "node:crypto";
import net from "node:net";

/** A FIFO whose reader waits for the next item, or gives up after a timeout. */
export class Queue<T> {
  readonly #items: T[] = [];
  readonly #waiters: ((v: T) => void)[] = [];

  push(v: T): void {
    const waiter = this.#waiters.shift();
    if (waiter) {
      waiter(v);
    } else {
      this.#items.push(v);
    }
  }

  /** The next item, or undefined after `ms` milliseconds. */
  poll(ms: number): Promise<T | undefined> {
    if (this.#items.length > 0) {
      return Promise.resolve(this.#items.shift());
    }
    return new Promise((resolve) => {
      const waiter = (v: T) => {
        clearTimeout(timer);
        resolve(v);
      };
      const timer = setTimeout(() => {
        this.#waiters.splice(this.#waiters.indexOf(waiter), 1);
        resolve(undefined);
      }, ms);
      this.#waiters.push(waiter);
    });
  }
}

export function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

const TERMINAL = ["completed", "rejected", "expired", "canceled", "failed"];

function proof(key: Uint8Array, label: string, first: Uint8Array, second: Uint8Array, clientId: string): string {
  return createHmac("sha256", key)
    .update(label, "ascii")
    .update(Buffer.of(0))
    .update(first)
    .update(second)
    .update(clientId, "utf8")
    .digest("hex");
}

export function errorCode(response: any): string {
  return response?.error?.data?.code;
}

export class LocalClient {
  readonly #socket: net.Socket;
  /** Frames as they arrive; null at the end of the stream. */
  readonly #frames = new Queue<any>();
  readonly #events: any[] = [];
  #nextId = 1;

  private constructor(socket: net.Socket) {
    this.#socket = socket;
    let buffered = "";
    socket.setEncoding("utf8");
    socket.on("data", (chunk: string) => {
      buffered += chunk;
      let end;
      while ((end = buffered.indexOf("\n")) >= 0) {
        this.#frames.push(JSON.parse(buffered.slice(0, end)));
        buffered = buffered.slice(end + 1);
      }
    });
    socket.on("close", () => this.#frames.push(null));
    socket.on("error", () => {});
  }

  /** Connects to a socket or a pipe, retrying for 5 seconds while a Windows pipe has no free instance. */
  static async connect(path: string): Promise<LocalClient> {
    const deadline = Date.now() + 5000;
    for (;;) {
      try {
        const socket = await new Promise<net.Socket>((resolve, reject) => {
          const s = net.connect(path, () => resolve(s));
          s.once("error", reject);
        });
        return new LocalClient(socket);
      } catch (e) {
        if (Date.now() > deadline) {
          throw e;
        }
        await sleep(10);
      }
    }
  }

  send(frame: unknown): void {
    this.#socket.write(JSON.stringify(frame) + "\n");
  }

  sendRequest(method: string, params: unknown): number {
    const id = this.#nextId++;
    this.send({ jsonrpc: "2.0", id, method, params });
    return id;
  }

  /** The next frame, or null at the end of the stream. */
  async recv(): Promise<any> {
    const f = await this.#frames.poll(5000);
    assert.notEqual(f, undefined, "a frame in time");
    return f;
  }

  /** True if the Provider closes the connection without sending another frame. */
  async closed(): Promise<boolean> {
    return (await this.recv()) === null;
  }

  async response(id: number): Promise<any> {
    for (;;) {
      const f = await this.recv();
      assert.notEqual(f, null, "connection open");
      if (f.method === "pwc.event") {
        this.#events.push(f.params);
        continue;
      }
      assert.equal(f.id, id, `unexpected frame ${JSON.stringify(f)}`);
      return f;
    }
  }

  call(method: string, params: unknown): Promise<any> {
    return this.response(this.sendRequest(method, params));
  }

  async ok(method: string, params: unknown): Promise<any> {
    const r = await this.call(method, params);
    assert.ok("result" in r, `${method} failed: ${JSON.stringify(r)}`);
    return r.result;
  }

  async fails(method: string, params: unknown): Promise<string> {
    const r = await this.call(method, params);
    assert.ok("error" in r, `${method} unexpectedly succeeded: ${JSON.stringify(r)}`);
    return errorCode(r);
  }

  async nextEvent(): Promise<any> {
    if (this.#events.length > 0) {
      return this.#events.shift();
    }
    for (;;) {
      const f = await this.recv();
      assert.notEqual(f, null, "connection open");
      if (f.method === "pwc.event") {
        return f.params;
      }
    }
  }

  /** Fails if a frame arrives within a short time. */
  async noEvent(): Promise<void> {
    assert.deepEqual(this.#events, [], "unexpected events");
    const f = await this.#frames.poll(200);
    assert.equal(f, undefined, `unexpected frame ${JSON.stringify(f)}`);
  }

  hello(): Promise<any> {
    return this.ok("local.hello", { protocols: ["pwc-local/1"] });
  }

  /** The raw response to `local.authenticate`; a successful one has its server proof checked. */
  async authenticate(hello: any, clientId: string, secret: Uint8Array): Promise<any> {
    const serverNonce = Buffer.from(hello.server_nonce, "hex");
    const clientNonce = Buffer.alloc(32, 7);
    const r = await this.call("local.authenticate", {
      client_id: clientId,
      client_nonce: clientNonce.toString("hex"),
      client_proof: proof(secret, "PWC-LOCAL-1 client", serverNonce, clientNonce, clientId),
    });
    if ("result" in r) {
      assert.equal(r.result.server_proof, proof(secret, "PWC-LOCAL-1 provider", clientNonce, serverNonce, clientId));
    }
    return r;
  }

  /** Polls `operation.get` until the Operation is terminal. */
  async waitFor(operationId: string): Promise<any> {
    const deadline = Date.now() + 5000;
    for (;;) {
      const op = await this.ok("operation.get", { operation_id: operationId });
      if (TERMINAL.includes(op.state)) {
        return op;
      }
      assert.ok(Date.now() < deadline, `Operation ${operationId} still ${op.state}`);
      await sleep(20);
    }
  }

  close(): void {
    this.#socket.destroy();
  }
}
