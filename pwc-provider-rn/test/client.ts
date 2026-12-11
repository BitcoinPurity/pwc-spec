// The REMOTE Client of the tests: pwc-client-js, with its records in memory.
import assert from "node:assert/strict";

import { Invitation, type Pairing, type Storage } from "../../pwc-client-js/src/index.ts";
import { RemoteServer, type PairedClient, type RemotePairingPrompt } from "../src/api.ts";
import { provider, type ProviderOptions, type Prompts, type T } from "./harness.ts";
import { relay } from "./relay.ts";

const TERMINAL = ["completed", "rejected", "expired", "canceled", "failed"];

export class MemoryStorage implements Storage {
  readonly data = new Map<string, string>();

  async get(key: string) {
    return this.data.get(key);
  }

  async set(key: string, value: string) {
    this.data.set(key, value);
  }

  async delete(key: string) {
    this.data.delete(key);
  }
}

export type Paired = { pairing: Pairing; client: PairedClient; prompt: RemotePairingPrompt; storage: MemoryStorage };

/**
 * Pairs a Client listening on `relay` through the server: the wallet's User approves the prompt, and the Client's
 * User confirms the same code.
 */
export async function pair(
  t: T,
  server: RemoteServer,
  prompts: Prompts,
  relay: string,
  options: { name?: string; delegator?: boolean } = {},
): Promise<Paired> {
  const storage = new MemoryStorage();
  const invitation = await Invitation.start(storage, {
    name: options.name ?? "RN test app",
    relays: [relay],
    delegator: options.delegator,
  });
  let pairing: Pairing | undefined;
  t.after(() => (pairing ? pairing.close() : invitation.close()));
  const answered = invitation.answer();
  const paired = server.pair(invitation.uri);
  const prompt = await prompts.next("remotePairing");
  prompt.approve();
  const client = await paired;
  const comparison = await answered;
  assert.equal(comparison.sas, prompt.sas);
  pairing = await comparison.confirm(true);
  return { pairing, client, prompt, storage };
}

export type Call = (method: string, params?: Record<string, unknown>) => Promise<any>;

/** The Operation once it has ended. */
export async function settled(call: Call, op: any): Promise<any> {
  while (!TERMINAL.includes(op.state)) {
    await new Promise((resolve) => setTimeout(resolve, 50));
    op = await call("operation.get", { operation_id: op.operation_id });
  }
  return op;
}

/**
 * The result of a request that is sent again until it is answered: a server that has just started may not yet
 * listen on the relay, which keeps no messages.
 */
export async function whenAnswered(call: Call, method: string, params: Record<string, unknown> = {}): Promise<any> {
  for (;;) {
    const attempt = call(method, params);
    attempt.catch(() => {});
    const timeout = new Promise<boolean>((resolve) => setTimeout(resolve, 2000, false));
    if (await Promise.race([attempt.then(() => true), timeout])) {
      return attempt;
    }
  }
}

/**
 * A Provider served through a loopback relay, and a Client paired with it that holds `scopes` on the main regtest
 * wallet.
 */
export async function connected(t: T, scopes: string[], options: ProviderOptions = {}) {
  const url = await relay(t);
  const h = provider(t, options);
  const server = RemoteServer.start(h.provider, { relays: [url] });
  t.after(() => server.close());
  const { pairing, client } = await pair(t, server, h.prompts, url, { name: "Test app" });
  const call: Call = (m, params) => pairing.request(m, params);
  const op = await call("session.requestPermissions", { scopes, idempotency_key: "granted" });
  const prompt = await h.prompts.next("permission");
  prompt.grant({ network: "regtest", scopes, walletIds: ["w-regtest-main"], accountIds: [] });
  assert.equal((await settled(call, op)).state, "completed");
  return { ...h, call, client, pairing, server, url };
}

/** The error code of a request that fails. */
export async function fails(call: Call, method: string, params: Record<string, unknown>): Promise<string> {
  try {
    await call(method, params);
  } catch (e: any) {
    return e.code;
  }
  throw new Error(`${method} succeeded`);
}
