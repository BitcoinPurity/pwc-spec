// A Provider on the in-memory wallet, served on a temporary endpoint; prompts are queued for the test.
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import {
  defaultConfig,
  LocalServer,
  MemoryBackend,
  PairingPrompt,
  PermissionPrompt,
  Provider,
  type Config,
  type GrantChoice,
  type PermissionRequest,
  type Prompt,
  type WalletBackend,
} from "../src/index.ts";
import { LocalClient, Queue } from "./local-client.ts";

export const WINDOWS = process.platform === "win32";

export type Paired = { client: LocalClient; clientId: string; secret: Uint8Array };

/**
 * Serves on a temporary directory on macOS and Linux; on Windows, whose pipe namespace every test shares, on a pipe
 * with its own provider id.
 */
export function serve(provider: Provider, tmp: string): LocalServer {
  return WINDOWS
    ? LocalServer.start(provider, { providerId: `pwc-test-${randomUUID()}` })
    : LocalServer.start(provider, { directory: join(tmp, "run") });
}

export function tempDir(): string {
  return mkdtempSync(join(tmpdir(), "pwc-"));
}

/** Waits for the next item of `prompts` and checks that it is a `kind`. */
export async function nextPrompt<T extends Prompt>(
  prompts: Queue<Prompt>,
  kind: Function & { prototype: T },
  ms = 5000,
): Promise<T> {
  const p = await prompts.poll(ms);
  assert.ok(p instanceof kind, `a ${kind.name}, not ${p}`);
  return p as T;
}

export class Harness {
  readonly tmp = tempDir();
  readonly memory: MemoryBackend;
  readonly provider: Provider;
  readonly server: LocalServer;
  readonly prompts: Queue<Prompt>;
  readonly #ownsMemory: boolean;
  readonly #clients: LocalClient[] = [];

  private constructor(memory: MemoryBackend, provider: Provider, prompts: Queue<Prompt>, ownsMemory: boolean) {
    this.memory = memory;
    this.provider = provider;
    this.prompts = prompts;
    this.#ownsMemory = ownsMemory;
    this.server = serve(provider, this.tmp);
  }

  /** A Provider on `backend(memory)`, for example a JavaScript backend that wraps the in-memory one. */
  static start(config: Config = defaultConfig(), backend: (m: MemoryBackend) => WalletBackend = (m) => m): Harness {
    const memory = MemoryBackend.demo();
    const prompts = new Queue<Prompt>();
    const provider = Provider.create(backend(memory), config, (p) => prompts.push(p));
    return new Harness(memory, provider, prompts, true);
  }

  /** Serves an existing Provider whose prompts arrive in `prompts`; `memory` stays open. */
  static serve(memory: MemoryBackend, provider: Provider, prompts: Queue<Prompt>): Harness {
    return new Harness(memory, provider, prompts, false);
  }

  socket(): string {
    return this.server.path();
  }

  nextPrompt<T extends Prompt>(kind: Function & { prototype: T }): Promise<T> {
    return nextPrompt(this.prompts, kind);
  }

  async noPrompt(): Promise<void> {
    assert.equal(await this.prompts.poll(200), undefined, "unexpected prompt");
  }

  async connect(): Promise<LocalClient> {
    const c = await LocalClient.connect(this.socket());
    this.#clients.push(c);
    return c;
  }

  /** Pairs a new Client, approving the pairing prompt. */
  async pair(): Promise<Paired> {
    const client = await this.connect();
    await client.hello();
    const id = client.sendRequest("local.pair", { client_name: "Test client", pairing_code: "123456" });
    (await this.nextPrompt(PairingPrompt)).approve();
    const r = (await client.response(id)).result;
    return { client, clientId: r.client_id, secret: Buffer.from(r.client_secret, "hex") };
  }

  /** Opens a connection and authenticates a paired Client. */
  async login(clientId: string, secret: Uint8Array): Promise<LocalClient> {
    const c = await this.connect();
    const r = await c.authenticate(await c.hello(), clientId, secret);
    assert.ok("result" in r, `authentication failed: ${JSON.stringify(r)}`);
    return c;
  }

  /** What a User grants when approving exactly what was asked (as the Rust tests and the demo do). */
  asRequested(r: PermissionRequest): GrantChoice {
    const network = r.network ?? "regtest";
    let walletIds = r.walletIds;
    if (walletIds.length === 0 && r.accountIds.length === 0) {
      walletIds = this.memory
        .wallets()
        .filter((w) => w.network === network)
        .map((w) => w.walletId);
    }
    return {
      network,
      scopes: r.scopes,
      walletIds,
      accountIds: r.accountIds,
      expiresAt: r.expiresAt,
      constraints: r.constraints,
    };
  }

  /** Requests `params` and approves them as requested; returns the completed Operation. */
  async grant(c: LocalClient, params: Record<string, unknown>): Promise<any> {
    const op = await c.ok("session.requestPermissions", { idempotency_key: `k-${randomUUID()}`, ...params });
    const p = await this.nextPrompt(PermissionPrompt);
    p.grant(this.asRequested(p.request()));
    const done = await c.waitFor(op.operation_id);
    assert.equal(done.state, "completed", JSON.stringify(done));
    return done;
  }

  /** Pairs a Client and grants it `scopes` on every regtest wallet. */
  async client(...scopes: string[]): Promise<Paired> {
    const p = await this.pair();
    if (scopes.length > 0) {
      await this.grant(p.client, { scopes });
      if (scopes.includes("events:read")) {
        assert.equal((await p.client.nextEvent()).event_type, "operation.stateChanged");
      }
    }
    return p;
  }

  async close(): Promise<void> {
    for (const c of this.#clients) {
      c.close();
    }
    await this.server.close();
    this.provider.close();
    if (this.#ownsMemory) {
      this.memory.close();
    }
    rmSync(this.tmp, { recursive: true, force: true });
  }
}
