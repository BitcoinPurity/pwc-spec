import { test } from "node:test";
import assert from "node:assert/strict";

import { defaultConfig, MemoryBackend, Provider, StateError, type Prompt } from "../src/index.ts";
import { Harness } from "./harness.ts";
import { Queue } from "./local-client.ts";

test("a restored Provider keeps the credentials and the grants", async (t) => {
  const h = Harness.start();
  t.after(() => h.close());
  const p = await h.client("wallets:read");
  const snapshot = h.provider.saveState();
  assert.ok(snapshot instanceof Uint8Array);
  const prompts = new Queue<Prompt>();
  const config = { ...defaultConfig(), providerName: "Restored" };
  const restored = Provider.withState(h.memory, config, (prompt) => prompts.push(prompt), snapshot);
  const again = Harness.serve(h.memory, restored, prompts);
  t.after(() => again.close());
  assert.deepEqual(restored.config(), config);
  assert.deepEqual(restored.pairedClients(), h.provider.pairedClients());
  assert.deepEqual(restored.grants(), h.provider.grants());
  const c = await again.login(p.clientId, p.secret);
  assert.equal((await c.ok("wallet.list", {})).wallets.length, 2);
  assert.equal((await c.ok("pwc.getCapabilities", {})).provider.name, "Restored");
});

test("corrupt or unknown snapshots are refused", (t) => {
  const memory = MemoryBackend.demo();
  t.after(() => memory.close());
  const restore = (text: string) =>
    Provider.withState(memory, defaultConfig(), (p) => p.reject(), new TextEncoder().encode(text));
  assert.throws(
    () => restore("not json"),
    (e) => e instanceof StateError && e.kind === "CORRUPT",
  );
  assert.throws(
    () => restore('{"version":99}'),
    (e) =>
      e instanceof StateError && e.kind === "UNSUPPORTED_VERSION" && e.message === "unsupported Provider state version 99",
  );
});

test("an invalid configuration is refused", (t) => {
  const memory = MemoryBackend.demo();
  t.after(() => memory.close());
  const create = (config: object) => Provider.create(memory, { ...defaultConfig(), ...config }, (p) => p.reject());
  assert.throws(() => create({ eventBuffer: 0 }), TypeError);
  assert.throws(() => create({ helloTimeoutMs: -1 }), TypeError);
  assert.throws(() => create({ pairingLimit: { max: 1.5, windowMs: 1000 } }), TypeError);
});
