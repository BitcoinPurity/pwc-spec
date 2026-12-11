import { test } from "node:test";
import assert from "node:assert/strict";

import { defaultConfig, defaultLimits } from "../src/index.ts";

test("defaults are those of the Rust library", () => {
  const c = defaultConfig();
  assert.equal(c.providerName, "PWC Provider");
  assert.equal(c.providerVersion, "0.1.0");
  assert.equal(c.helloTimeoutMs, 10_000);
  assert.equal(c.authTimeoutMs, 60_000);
  assert.equal(c.pairingTimeoutMs, 300_000);
  assert.equal(c.approvalTimeoutMs, 300_000);
  assert.equal(c.reservationTtlMs, 600_000);
  assert.deepEqual(c.pairingLimit, { max: 10, windowMs: 60_000 });
  assert.deepEqual(c.authFailureLimit, { max: 10, windowMs: 60_000 });
  assert.equal(c.authFailureDelayMs, 100);
  assert.deepEqual(c.promptLimit, { max: 10, windowMs: 60_000 });
  assert.equal(c.eventBuffer, 1024);
  assert.equal(c.delegation, false);
  assert.deepEqual(c.limits, defaultLimits());
});

test("limit defaults are those of the API contract", () => {
  assert.deepEqual(defaultLimits(), {
    maxPageSize: 100,
    maxPsbtBytes: 100_000,
    maxCombinePsbts: 5,
    maxRawTransactionBytes: 400_000,
    maxMessageBytes: 65_536,
    maxConcurrentOperations: 8,
    operationRetentionSeconds: 86_400,
    highFeeRate: 500_000,
  });
});

test("each call gives a new object, to change with a spread", () => {
  const c = { ...defaultConfig(), providerName: "Host wallet", eventBuffer: 8 };
  assert.equal(c.providerName, "Host wallet");
  assert.equal(c.eventBuffer, 8);
  assert.equal(c.approvalTimeoutMs, defaultConfig().approvalTimeoutMs);
  c.limits.maxPageSize = 10;
  assert.equal(defaultConfig().limits.maxPageSize, 100);
  assert.notEqual(defaultConfig(), defaultConfig());
});
