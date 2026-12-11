import { test } from "node:test";
import assert from "node:assert/strict";

import { PermissionPrompt } from "../src/index.ts";
import { Harness } from "./harness.ts";

function harness(t: { after: (f: () => Promise<void>) => void }): Harness {
  const h = Harness.start();
  t.after(() => h.close());
  return h;
}

test("the permission prompt carries the request, and a grant choice creates a grant", async (t) => {
  const h = harness(t);
  const p = await h.pair();
  const until = new Date(Date.now() + 86_400_000);
  const op = await p.client.ok("session.requestPermissions", {
    scopes: ["wallets:read", "balances:read"],
    network: "regtest",
    wallet_ids: ["w-regtest-main", "no-such-wallet"],
    expires_at: until.toISOString(),
    constraints: { max_amount_sats_per_request: "50000" },
    idempotency_key: "k-1",
  });
  const prompt = await h.nextPrompt(PermissionPrompt);
  const r = prompt.request();
  assert.equal(r.requester.clientId, p.clientId);
  assert.equal(r.requester.claimedName, "Test client");
  assert.equal(r.requester.remote, null);
  assert.equal(r.requester.delegation, null);
  assert.deepEqual(r.scopes, ["wallets:read", "balances:read"]);
  assert.equal(r.network, "regtest");
  assert.deepEqual(r.walletIds, ["w-regtest-main"], "unknown wallets removed");
  assert.deepEqual(r.accountIds, []);
  assert.deepEqual(r.expiresAt, until);
  assert.deepEqual(r.constraints, { maxAmountSatsPerRequest: 50_000, validUntil: null });
  assert.ok(String(prompt).includes("Permission request from"));
  prompt.grant(h.asRequested(r));
  assert.throws(() => prompt.grant(h.asRequested(r)), /already answered/);
  assert.equal((await p.client.waitFor(op.operation_id)).state, "completed");

  const grants = h.provider.grants();
  assert.equal(grants.length, 1);
  const g = grants[0]!;
  assert.equal(g.clientId, p.clientId);
  assert.equal(g.network, "regtest");
  assert.deepEqual(g.scopes, ["wallets:read", "balances:read"]);
  assert.deepEqual(g.walletIds, ["w-regtest-main"]);
  assert.deepEqual(g.accountIds, []);
  assert.deepEqual(g.expiresAt, until);
  assert.equal(g.status, "active");
  assert.deepEqual(g.constraints, { maxAmountSatsPerRequest: 50_000, validUntil: null });
  assert.ok(g.createdAt.getTime() < Date.now() + 1000);
  const wallets = (await p.client.ok("wallet.list", {})).wallets;
  assert.deepEqual(
    wallets.map((w: any) => w.wallet_id),
    ["w-regtest-main"],
  );
  assert.equal(h.provider.revokeGrant(g.grantId), true);
  assert.equal(h.provider.revokeGrant("no-such-grant"), false);
  assert.equal(h.provider.grants()[0]!.status, "revoked");
  assert.equal(await p.client.fails("wallet.list", {}), "PERMISSION_REVOKED");
});

test("a rejected permission request", async (t) => {
  const h = harness(t);
  const p = await h.pair();
  const op = await p.client.ok("session.requestPermissions", { scopes: ["wallets:read"], idempotency_key: "k-1" });
  const prompt = await h.nextPrompt(PermissionPrompt);
  assert.equal(prompt.request().network, null);
  assert.equal(prompt.request().expiresAt, null);
  assert.equal(prompt.request().constraints, null);
  prompt.reject();
  assert.equal((await p.client.waitFor(op.operation_id)).state, "rejected");
  assert.deepEqual(h.provider.grants(), []);
});

test("the grant choice is validated", async (t) => {
  const h = harness(t);
  const p = await h.pair();
  await p.client.ok("session.requestPermissions", { scopes: ["wallets:read"], idempotency_key: "k-1" });
  const prompt = await h.nextPrompt(PermissionPrompt);
  const choice = h.asRequested(prompt.request());
  assert.throws(() => prompt.grant({ ...choice, network: "Not A Network" }), TypeError);
  assert.throws(() => prompt.grant({ ...choice, scopes: ["no:such"] }), TypeError);
  assert.throws(() => prompt.grant({ ...choice, expiresAt: new Date(Number.NaN) }), TypeError);
  assert.throws(
    () => prompt.grant({ ...choice, constraints: { maxAmountSatsPerRequest: 0, validUntil: null } }),
    TypeError,
  );
  prompt.grant(choice);
});
