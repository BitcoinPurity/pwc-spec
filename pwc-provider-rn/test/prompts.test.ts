import { test } from "node:test";
import assert from "node:assert/strict";

import {
  MessageSignPrompt,
  PermissionPrompt,
  Provider,
  PsbtSignPrompt,
  RemoteError,
  RemotePairingPrompt,
  RemoteServer,
  type Prompt,
} from "../src/api.ts";
import { pair, settled, type Call } from "./client.ts";
import { provider, waitFor, type T } from "./harness.ts";
import { relay } from "./relay.ts";

const WPKH = "a-regtest-wpkh";
const SCOPES = ["utxos:read", "psbt:create", "psbt:sign", "messages:sign"];

function uri(n: number): string {
  const secret = n.toString(16).padStart(32, "0");
  return (
    "pwc-remote://79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798" +
    `?v=1&secret=${secret}&relay=wss%3A%2F%2Frelay.example&name=App%20${n}`
  );
}

function answered(e: unknown) {
  return e instanceof Error && e.constructor === Error && e.message === "the prompt was already answered";
}

async function paired(t: T, scopes: string[]) {
  const url = await relay(t);
  const h = provider(t);
  const s = RemoteServer.start(h.provider, { relays: [url] });
  t.after(() => s.close());
  const { pairing, client } = await pair(t, s, h.prompts, url, { name: "Signing app" });
  const call: Call = (m, params) => pairing.request(m, params);
  const op = await call("session.requestPermissions", { scopes, idempotency_key: "p-1" });
  const prompt = await h.prompts.next("permission");
  prompt.grant({ network: "regtest", scopes, walletIds: ["w-regtest-main"], accountIds: [] });
  assert.equal((await settled(call, op)).state, "completed");
  return { ...h, call, client };
}

test("a pairing prompt", async (t) => {
  const { provider: p, prompts } = provider(t);
  const s = RemoteServer.start(p, { relays: ["wss://relay.example"] });
  t.after(() => s.close());
  void s.pair(uri(1)).catch(() => {});
  const prompt = await prompts.next("remotePairing");
  assert.ok(prompt instanceof RemotePairingPrompt);
  assert.equal(prompt.kind, "remotePairing");
  assert.equal(prompt.claimedName, "App 1");
  assert.deepEqual(prompt.relays, ["wss://relay.example"]);
  assert.match(prompt.sas, /^[0-9]{6}$/);
  assert.equal(prompt.clientKey, "79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798");
  assert.equal(prompt.isDelegator, false);
  assert.equal(prompt.isWithdrawn(), false);
  assert.ok(String(prompt).includes(prompt.sas) && String(prompt).includes("unverified"), String(prompt));
  prompt.reject();
  assert.throws(() => prompt.approve(), answered);
  assert.throws(() => prompt.reject(), answered);
});

test("a permission prompt, its grant and its checks", async (t) => {
  const url = await relay(t);
  const { provider: p, prompts } = provider(t);
  const s = RemoteServer.start(p, { relays: [url] });
  t.after(() => s.close());
  const { pairing, client } = await pair(t, s, prompts, url, { name: "Shop app" });
  const call: Call = (m, params) => pairing.request(m, params);
  const expires = new Date(Date.now() + 3_600_000);
  const op = await call("session.requestPermissions", {
    scopes: ["wallets:read", "balances:read"],
    network: "regtest",
    expires_at: expires.toISOString(),
    constraints: { max_amount_sats_per_request: "50000" },
    idempotency_key: "p-1",
  });
  const prompt = await prompts.next("permission");
  assert.ok(prompt instanceof PermissionPrompt);
  assert.deepEqual(prompt.requester, {
    clientId: client.clientId,
    claimedName: "Shop app",
    remote: client.remote,
    delegation: undefined,
  });
  assert.deepEqual(prompt.scopes, ["wallets:read", "balances:read"]);
  assert.equal(prompt.network, "regtest");
  assert.deepEqual(prompt.walletIds, []);
  assert.deepEqual(prompt.accountIds, []);
  assert.ok(prompt.expiresAt instanceof Date);
  assert.equal(prompt.constraints?.maxAmountSatsPerRequest, 50_000);
  assert.ok(String(prompt).includes("Shop app"), String(prompt));

  const choice = {
    network: "regtest",
    scopes: prompt.scopes,
    walletIds: ["w-regtest-main"],
    accountIds: [],
    expiresAt: prompt.expiresAt,
    constraints: prompt.constraints,
  };
  assert.throws(() => prompt.grant({ ...choice, walletIds: ["not an id!"] }), TypeError);
  assert.throws(() => prompt.grant({ ...choice, constraints: { maxAmountSatsPerRequest: 0 } }), TypeError);
  assert.throws(() => prompt.grant({ ...choice, expiresAt: new Date(Date.UTC(10000, 0)) }), TypeError);
  assert.equal(prompt.isWithdrawn(), false);
  prompt.grant({ ...choice, scopes: [...prompt.scopes, "utxos:read"] });
  assert.throws(() => prompt.grant(choice), answered);
  assert.throws(() => prompt.reject(), answered);
  assert.equal((await settled(call, op)).state, "completed");

  const [g] = p.grants();
  assert.ok(g);
  assert.equal(g.clientId, client.clientId);
  assert.equal(g.network, "regtest");
  assert.deepEqual(g.scopes, ["wallets:read", "balances:read"]);
  assert.deepEqual(g.walletIds, ["w-regtest-main"]);
  assert.deepEqual(g.accountIds, []);
  assert.equal(g.status, "active");
  assert.ok(g.createdAt instanceof Date);
  assert.ok(g.expiresAt instanceof Date);
  assert.equal(g.constraints?.maxAmountSatsPerRequest, 50_000);
  assert.equal(p.revokeGrant(g.grantId), true);
  assert.equal(p.grants()[0]?.status, "revoked");
  assert.equal(p.revokeGrant(g.grantId), false);

  const refused = await call("session.requestPermissions", { scopes: ["wallets:read"], idempotency_key: "p-2" });
  (await prompts.next("permission")).reject();
  assert.equal((await settled(call, refused)).state, "rejected");
  p.unpairClient(client.clientId);
  assert.deepEqual(p.pairedClients(), []);
});

test("a PSBT signing prompt", async (t) => {
  const { memory, prompts, call } = await paired(t, SCOPES);
  const to = memory.receiveAddress("a-regtest-watch").address;
  const created = (
    await settled(
      call,
      await call("psbt.create", {
        account_id: WPKH,
        outputs: [{ address: to, amount_sats: "300000" }],
        fee_policy: { type: "wallet_estimate", target_blocks: 6 },
        idempotency_key: "c",
      }),
    )
  ).result;
  const op = await call("psbt.sign", { account_id: WPKH, psbt: created.psbt, idempotency_key: "s" });
  const prompt = await prompts.next("psbtSign");
  assert.ok(prompt instanceof PsbtSignPrompt);
  assert.equal(prompt.requester.claimedName, "Signing app");
  assert.equal(prompt.accountId, WPKH);
  assert.equal(prompt.network, "regtest");
  assert.deepEqual(prompt.inputsToSign, [0]);
  assert.equal(prompt.inputCount, 1);
  assert.equal(prompt.feeSats, Number(created.fee_sats));
  assert.equal(prompt.feeRateSatPerKvb, 2000);
  assert.deepEqual(prompt.psbt, new Uint8Array(Buffer.from(created.psbt, "base64")));
  const payment = prompt.outputs.find((o) => !o.toThisAccount);
  assert.deepEqual(payment, {
    address: to,
    scriptPubKey: payment?.scriptPubKey,
    amountSats: 300_000,
    toThisAccount: false,
  });
  assert.match(payment.scriptPubKey, /^0014[0-9a-f]{40}$/);
  assert.ok(String(prompt).includes(`pay 300000 sat to ${to}`), String(prompt));
  prompt.approve();
  assert.throws(() => prompt.approve(), answered);
  const done = await settled(call, op);
  assert.equal(done.state, "completed", JSON.stringify(done));
  assert.equal(done.result.signing_status, "complete");

  const again = await call("psbt.sign", { account_id: WPKH, psbt: created.psbt, idempotency_key: "s-2" });
  (await prompts.next("psbtSign")).reject();
  assert.equal((await settled(call, again)).state, "rejected");
});

test("a message signing prompt", async (t) => {
  const { prompts, call } = await paired(t, SCOPES);
  const address = (await call("utxo.list", { account_id: WPKH })).utxos[0].address;
  const message = "Zahlung an Café – 支付 ✓  \n\t ";
  const op = await call("message.sign", { account_id: WPKH, address, message, format: "bip322-simple", idempotency_key: "m" });
  const prompt = await prompts.next("messageSign");
  assert.ok(prompt instanceof MessageSignPrompt);
  assert.equal(prompt.requester.claimedName, "Signing app");
  assert.equal(prompt.accountId, WPKH);
  assert.equal(prompt.network, "regtest");
  assert.equal(prompt.address, address);
  assert.equal(prompt.message, message);
  assert.equal(prompt.format, "bip322-simple");
  prompt.approve();
  const signed = await settled(call, op);
  assert.equal(signed.state, "completed");
  const valid = await call("message.verify", {
    network: "regtest",
    address,
    message,
    signature: signed.result.signature,
    format: "bip322-simple",
  });
  assert.equal(valid.valid, true);
});

test("prompts are delivered one at a time, in order", async (t) => {
  const { memory } = provider(t);
  const delivered: string[] = [];
  let release: (() => void) | undefined;
  const p = Provider.create({
    backend: memory,
    onPrompt: async (prompt: Prompt) => {
      assert.ok(prompt instanceof RemotePairingPrompt);
      delivered.push(prompt.claimedName);
      await new Promise<void>((resolve) => (release = resolve));
      prompt.reject();
    },
  });
  t.after(() => p.close());
  const s = RemoteServer.start(p, { relays: ["wss://relay.example"] });
  t.after(() => s.close());
  const first = s.pair(uri(1));
  await waitFor(() => delivered.length === 1, "the first prompt");
  const second = s.pair(uri(2));
  await new Promise((resolve) => setTimeout(resolve, 200));
  assert.deepEqual(delivered, ["App 1"]);
  release!();
  await assert.rejects(first, (e) => e instanceof RemoteError && e.kind === "REFUSED");
  await waitFor(() => delivered.length === 2, "the second prompt");
  assert.deepEqual(delivered, ["App 1", "App 2"]);
  release!();
  await assert.rejects(second, (e) => e instanceof RemoteError && e.kind === "REFUSED");
});

test("an exception or a rejected Promise of onPrompt is printed and the next prompt is delivered", async (t) => {
  const { memory } = provider(t);
  const seen: string[] = [];
  const printed: unknown[][] = [];
  const error = console.error;
  console.error = (...args: unknown[]) => printed.push(args);
  t.after(() => (console.error = error));
  const p = Provider.create({
    backend: memory,
    onPrompt: (prompt) => {
      assert.ok(prompt instanceof RemotePairingPrompt);
      seen.push(prompt.claimedName);
      prompt.reject();
      if (seen.length === 1) {
        throw new Error("the host failed");
      }
      return Promise.reject(new Error("the host failed again"));
    },
  });
  t.after(() => p.close());
  const s = RemoteServer.start(p, { relays: ["wss://relay.example"] });
  t.after(() => s.close());
  await assert.rejects(s.pair(uri(1)), (e) => e instanceof RemoteError && e.kind === "REFUSED");
  await assert.rejects(s.pair(uri(2)), (e) => e instanceof RemoteError && e.kind === "REFUSED");
  await assert.rejects(s.pair(uri(3)), (e) => e instanceof RemoteError && e.kind === "REFUSED");
  assert.deepEqual(seen, ["App 1", "App 2", "App 3"]);
  const messages = printed.flat().flatMap((a) => (a instanceof Error ? [a.message] : []));
  assert.deepEqual(messages, ["the host failed", "the host failed again", "the host failed again"]);
});

test("close refuses the prompts that wait and ends the delivery", async (t) => {
  const { memory } = provider(t);
  const delivered: RemotePairingPrompt[] = [];
  const p = Provider.create({
    backend: memory,
    onPrompt: (prompt) => {
      assert.ok(prompt instanceof RemotePairingPrompt);
      delivered.push(prompt);
      return new Promise(() => {});
    },
  });
  const s = RemoteServer.start(p, { relays: ["wss://relay.example"] });
  t.after(() => s.close());
  const first = s.pair(uri(1));
  first.catch(() => {});
  await waitFor(() => delivered.length === 1, "the first prompt");
  const second = s.pair(uri(2));
  await new Promise((resolve) => setTimeout(resolve, 200));
  p.close();
  await assert.rejects(second, (e) => e instanceof RemoteError && e.kind === "REFUSED");
  await assert.rejects(s.pair(uri(3)), (e) => e instanceof RemoteError && e.kind === "REFUSED");
  assert.equal(delivered.length, 1);
  delivered[0]!.reject();
  await assert.rejects(first, (e) => e instanceof RemoteError && e.kind === "REFUSED");
});

test("a prompt never answered is refused when it is garbage-collected", async (t) => {
  const gc = (globalThis as { gc?: () => void }).gc;
  assert.ok(gc, "the tests run with --expose-gc");
  const { memory } = provider(t);
  let seen = 0;
  const p = Provider.create({ backend: memory, onPrompt: () => void seen++, config: { pairingTimeoutMs: 30_000 } });
  t.after(() => p.close());
  const s = RemoteServer.start(p, { relays: ["wss://relay.example"] });
  t.after(() => s.close());
  let settled = false;
  const pairing = s.pair(uri(1)).finally(() => (settled = true));
  pairing.catch(() => {});
  await waitFor(() => seen === 1, "the prompt");
  for (let i = 0; i < 100 && !settled; i++) {
    gc();
    await new Promise((resolve) => setTimeout(resolve, 20));
  }
  await assert.rejects(pairing, (e) => e instanceof RemoteError && e.kind === "REFUSED");
});
