// Against the Rust demo binary through its loopback relay. Build it first: `cargo build --bin pwc-provider` in pwc-provider/.
import { test, type TestContext } from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { ClientError, Invitation, PwcError, resume, type Pairing } from "../src/index.ts";
import { MemoryStorage } from "./scripted.ts";

const BIN = fileURLToPath(new URL("../../pwc-provider/target/debug/pwc-provider", import.meta.url));
const TERMINAL = ["completed", "failed", "cancelled", "expired"];

async function waitFor(condition: () => boolean, what: string, ms = 30_000) {
  const end = Date.now() + ms;
  while (!condition()) {
    if (Date.now() > end) {
      throw new Error(`waited in vain for ${what}`);
    }
    await new Promise((resolve) => setTimeout(resolve, 20));
  }
}

async function demo(t: TestContext) {
  assert.ok(existsSync(BIN), `${BIN} is missing: run cargo build --bin pwc-provider in pwc-provider/`);
  const dir = mkdtempSync(join(tmpdir(), "pwc-e2e-"));
  const child = spawn(BIN, ["--dir", dir, "--approve", "auto", "--delegation", "--loopback-relay-port", "0"], {
    stdio: ["pipe", "ignore", "pipe"],
  });
  let log = "";
  child.stderr.on("data", (d) => (log += d));
  t.after(async () => {
    // The demo reads standard input until it ends, also after SIGTERM.
    const exited = new Promise((resolve) => child.once("exit", resolve));
    child.stdin.end();
    child.kill();
    await exited;
    rmSync(dir, { recursive: true, force: true });
  });
  await waitFor(() => /loopback relay at ws:\/\/\S+/.test(log), "the loopback relay");
  return {
    relay: log.match(/loopback relay at (ws:\/\/\S+)/)![1]!,
    log: () => log,
    pair: (uri: string) => child.stdin.write(`${uri}\n`),
  };
}

type Call = (method: string, params: Record<string, unknown>) => Promise<any>;

/** Requests permissions and waits for the demo's approval. */
async function grant(call: Call, params: Record<string, unknown>) {
  let op = await call("session.requestPermissions", params);
  while (!TERMINAL.includes(op.state)) {
    await new Promise((resolve) => setTimeout(resolve, 50));
    op = await call("operation.get", { operation_id: op.operation_id });
  }
  return op;
}

test("pairing with the SAS of the wallet's prompt, Core methods, events and unpairing", async (t) => {
  const wallet = await demo(t);
  const storage = new MemoryStorage();
  const invitation = await Invitation.start(storage, { name: "e2e app", relays: [wallet.relay] });
  wallet.pair(invitation.uri);
  const comparison = await invitation.answer();
  assert.ok(wallet.log().includes(`authentication code: ${comparison.sas}`));
  assert.doesNotMatch(wallet.log(), /on behalf of websites/);
  const pairing = await comparison.confirm(true);
  t.after(() => pairing.close());
  assert.equal(pairing.provider.id, "pwc-provider");
  const info: any = await pairing.getSessionInfo();
  assert.deepEqual([info.client_id, info.session_id], [pairing.clientId, pairing.sessionId]);
  await assert.rejects(pairing.listWallets(), (e) => e instanceof PwcError);

  const call: Call = (m, p) => pairing.request(m, p);
  const op = await grant(call, { scopes: ["wallets:read", "events:read"], idempotency_key: "app-1" });
  assert.equal(op.state, "completed");
  const wallets: any = await pairing.listWallets();
  assert.ok(wallets.wallets.length > 0);

  const events: any[] = [];
  pairing.onEvent((e) => events.push(e));
  const grantId = op.result.grants[0].grant_id;
  await pairing.revokePermissions({ grant_id: grantId, idempotency_key: "app-r1" });
  await waitFor(() => events.some((e) => e.event_type === "grant.revoked"), "grant.revoked");
  assert.deepEqual(events.find((e) => e.event_type === "grant.revoked").payload, { grant_id: grantId });

  await pairing.ping();
  await pairing.unpair();
  assert.deepEqual(storage.records(), []);
  await assert.rejects(pairing.ping(), (e) => e instanceof ClientError && e.code === "closed");
});

test("a delegator: two origins with their own grants, the origin in the prompt, a private principal, a restart from the storage", async (t) => {
  const wallet = await demo(t);
  const storage = new MemoryStorage();
  const invitation = await Invitation.start(storage, { name: "e2e extension", relays: [wallet.relay], delegator: true });
  wallet.pair(invitation.uri);
  const comparison = await invitation.answer();
  assert.ok(wallet.log().includes(`authentication code: ${comparison.sas}`));
  assert.match(wallet.log(), /The application will act on behalf of websites/);
  let pairing: Pairing = await comparison.confirm(true);
  assert.equal(pairing.delegator, true);

  const shop = await pairing.openDelegate({ kind: "web_origin", origin: "https://shop.example", private: false });
  const news = await pairing.openDelegate({ kind: "web_origin", origin: "https://news.example", private: true });
  assert.equal(new Set([pairing.clientId, shop.clientId, news.clientId]).size, 3);
  const as =
    (delegateId: string): Call =>
    (m, p) =>
      pairing.delegated(delegateId, m, p);

  const shopOp = await grant(as(shop.delegateId), { scopes: ["wallets:read", "events:read"], idempotency_key: "shop-1" });
  assert.equal(shopOp.state, "completed");
  assert.match(wallet.log(), /the website "https:\/\/shop\.example" \(reported by the application;/);
  assert.equal((await as(shop.delegateId)("session.getPermissions", {})).grants.length, 1);
  assert.deepEqual((await as(news.delegateId)("session.getPermissions", {})).grants, []);
  assert.deepEqual(((await pairing.getPermissions()) as any).grants, []);
  await assert.rejects(as(news.delegateId)("wallet.list", {}), (e) => e instanceof PwcError);

  const newsOp = await grant(as(news.delegateId), { scopes: ["wallets:read"], idempotency_key: "news-1" });
  assert.equal(newsOp.state, "completed");
  assert.match(wallet.log(), /the website "https:\/\/news\.example" \(reported by the application, private browsing;/);
  assert.ok((await as(news.delegateId)("wallet.list", {})).wallets.length > 0);

  const delegatedEvents: [string, any][] = [];
  pairing.onDelegatedEvent((id, e) => delegatedEvents.push([id, e]));
  const shopGrant = shopOp.result.grants[0].grant_id;
  await as(shop.delegateId)("session.revokePermissions", { grant_id: shopGrant, idempotency_key: "shop-r1" });
  await waitFor(
    () => delegatedEvents.some(([id, e]) => id === shop.delegateId && e.event_type === "grant.revoked"),
    "grant.revoked of the shop",
  );

  pairing.close();
  const { pairings } = await resume(storage);
  pairing = pairings[0]!;
  t.after(() => pairing.close());
  assert.deepEqual(pairing.delegates.map((d) => d.delegateId).sort(), [shop.delegateId, news.delegateId].sort());
  const again = await as(news.delegateId)("session.requestPermissions", {
    scopes: ["wallets:read"],
    idempotency_key: "news-1",
  });
  assert.equal(again.operation_id, newsOp.operation_id, "one Operation for one idempotency_key");

  await pairing.closeDelegate(news.delegateId);
  await assert.rejects(
    as(news.delegateId)("wallet.list", {}),
    (e) => e instanceof PwcError && e.code === "UNAUTHENTICATED",
  );
  const newsAgain = await pairing.openDelegate({ kind: "web_origin", origin: "https://news.example", private: true });
  assert.notEqual(newsAgain.clientId, news.clientId, "a private principal ends with its session");
  assert.deepEqual((await as(newsAgain.delegateId)("session.getPermissions", {})).grants, []);
  await pairing.closeDelegate(shop.delegateId);
  const shopAgain = await pairing.openDelegate({ kind: "web_origin", origin: "https://shop.example", private: false });
  assert.equal(shopAgain.clientId, shop.clientId, "an origin keeps its client_id");

  await pairing.unpair();
  assert.deepEqual(storage.records(), []);
});
