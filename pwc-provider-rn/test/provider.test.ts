import { test } from "node:test";
import assert from "node:assert/strict";

import { defaultConfig, MemoryBackend, Provider, StateError } from "../src/api.ts";
import { provider } from "./harness.ts";

const DEFAULT_LIMITS = {
  maxPageSize: 100,
  maxPsbtBytes: 100_000,
  maxCombinePsbts: 5,
  maxRawTransactionBytes: 400_000,
  maxMessageBytes: 65_536,
  maxConcurrentOperations: 8,
  operationRetentionSeconds: 86_400,
  highFeeRate: 500_000,
};

function closedError(e: unknown) {
  return e instanceof Error && e.constructor === Error && e.message === "closed";
}

test("the defaults are the Rust library's REMOTE items, a new object at each call", () => {
  const c = defaultConfig();
  assert.deepEqual(c, {
    providerName: "PWC Provider",
    providerVersion: "0.1.0",
    limits: DEFAULT_LIMITS,
    pairingTimeoutMs: 300_000,
    approvalTimeoutMs: 300_000,
    reservationTtlMs: 600_000,
    promptLimit: { max: 10, windowMs: 60_000 },
    eventBuffer: 1024,
    delegation: false,
  });
  c.limits.maxPageSize = 1;
  assert.equal(defaultConfig().limits.maxPageSize, 100);
  assert.notEqual(defaultConfig(), defaultConfig());
});

test("a partial configuration and partial limits take the defaults for the rest", (t) => {
  const { provider: p } = provider(t, {
    config: { providerName: "Host wallet", approvalTimeoutMs: 1000, delegation: true, limits: { maxPageSize: 10 } },
  });
  assert.deepEqual(p.config, {
    ...defaultConfig(),
    providerName: "Host wallet",
    approvalTimeoutMs: 1000,
    delegation: true,
    limits: { ...DEFAULT_LIMITS, maxPageSize: 10 },
  });
  p.config.providerName = "changed";
  assert.equal(p.config.providerName, "Host wallet");
  assert.deepEqual(provider(t).provider.config, defaultConfig());
});

test("invalid options are refused", (t) => {
  const memory = MemoryBackend.demo();
  t.after(() => memory.close());
  const create = (config: object) => Provider.create({ backend: memory, onPrompt: () => {}, config });
  assert.throws(() => create({ eventBuffer: 0 }), TypeError);
  assert.throws(() => create({ pairingTimeoutMs: -1 }), TypeError);
  assert.throws(() => create({ reservationTtlMs: 0.5 }), TypeError);
  assert.throws(() => create({ promptLimit: { max: 1.5, windowMs: 1000 } }), TypeError);
  assert.throws(() => create({ limits: { highFeeRate: 2 ** 53 } }), TypeError);
});

test("a saved state restores the configuration it is given", (t) => {
  const { provider: p, memory } = provider(t);
  const state = p.saveState();
  assert.equal(typeof state, "string");
  assert.equal(JSON.parse(state).version, 1);
  const restored = Provider.create({ backend: memory, onPrompt: () => {}, state, config: { providerName: "Restored" } });
  t.after(() => restored.close());
  assert.equal(restored.config.providerName, "Restored");
  assert.deepEqual(restored.pairedClients(), []);
  assert.deepEqual(restored.grants(), []);
});

test("a corrupt state and a state of another version are refused", (t) => {
  const memory = MemoryBackend.demo();
  t.after(() => memory.close());
  const restore = (state: string) => Provider.create({ backend: memory, onPrompt: () => {}, state });
  assert.throws(
    () => restore("not json"),
    (e) => e instanceof StateError && e.kind === "CORRUPT" && e.name === "StateError",
  );
  assert.throws(
    () => restore('{"version":99}'),
    (e) =>
      e instanceof StateError && e.kind === "UNSUPPORTED_VERSION" && e.message === "unsupported Provider state version 99",
  );
});

test("events", (t) => {
  const { provider: p } = provider(t);
  const txid = "ab".repeat(32);
  p.notify({ type: "wallet.locked", walletId: "w-regtest-main" });
  p.notify({ type: "wallet.unlocked", walletId: "w-regtest-main" });
  p.notify({ type: "wallet.syncChanged", walletId: "w-regtest-main" });
  p.notify({ type: "account.balanceChanged", accountId: "a-regtest-wpkh" });
  p.notify({ type: "account.transactionChanged", accountId: "a-regtest-wpkh", txid, status: "confirmed" });
  assert.throws(() => p.notify({ type: "wallet.renamed", walletId: "w" } as never), TypeError);
  assert.throws(() => p.notify({ type: "wallet.locked" } as never), TypeError);
  assert.throws(() => p.notify({ type: "wallet.locked", walletId: "not an id!" }), TypeError);
  const changed = { type: "account.transactionChanged", accountId: "a-regtest-wpkh" } as const;
  assert.throws(() => p.notify({ ...changed, txid: "xyz", status: "confirmed" }), TypeError);
  assert.throws(() => p.notify({ ...changed, txid, status: "lost" as never }), TypeError);
});

test("the host methods of a Provider without Clients", (t) => {
  const { provider: p } = provider(t);
  assert.deepEqual(p.pairedClients(), []);
  assert.deepEqual(p.grants(), []);
  assert.equal(p.revokeGrant("g-none"), false);
  p.unpairClient("c-none");
  assert.deepEqual(p.delegatedPrincipals("c-none"), []);
  assert.equal(p.revokeDelegated("c-none"), false);
});

test("a closed Provider refuses calls", (t) => {
  const memory = MemoryBackend.demo();
  t.after(() => memory.close());
  const p = Provider.create({ backend: memory, onPrompt: () => {} });
  p.close();
  p.close();
  assert.throws(() => p.saveState(), closedError);
  assert.throws(() => p.config, closedError);
  assert.throws(() => p.grants(), closedError);
  assert.throws(() => p.notify({ type: "wallet.locked", walletId: "w-regtest-main" }), closedError);
  memory.close();
  assert.throws(() => Provider.create({ backend: memory, onPrompt: () => {} }), closedError);
});
