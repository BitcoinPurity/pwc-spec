import { test, type TestContext } from "node:test";
import assert from "node:assert/strict";

import { ClientError, Invitation, Pairing, PwcError, resume } from "../src/index.ts";
import { CLIENT_RELAY, MemoryStorage, Network, PROVIDER_RELAY, pwcEvent, ScriptedProvider, until } from "./scripted.ts";

const isClientError = (code: string) => (e: unknown) => e instanceof ClientError && e.code === code;

async function paired(t: TestContext) {
  const net = new Network(t);
  const storage = new MemoryStorage();
  const provider = new ScriptedProvider(net);
  const invitation = await Invitation.start(storage, { name: "Test app", relays: [CLIENT_RELAY] });
  provider.pair(invitation.uri);
  const pairing = await (await invitation.answer()).confirm(true);
  t.after(() => pairing.close());
  return { net, storage, provider, pairing };
}

test("the URI is returned after the invitation was saved, the pairing after it was saved; nothing else is written", async (t) => {
  const net = new Network(t);
  const storage = new MemoryStorage();
  const provider = new ScriptedProvider(net);
  const globals = Object.getOwnPropertyNames(globalThis);
  const invitation = await Invitation.start(storage, { name: "Test app", relays: [CLIENT_RELAY] });
  const id = invitation.id;
  assert.ok(invitation.uri.startsWith(`pwc-remote://${id}?v=1&secret=`));
  assert.doesNotMatch(invitation.uri, /delegator/);
  assert.deepEqual(storage.log, [`set pwc/invitation/${id}`, "set pwc/index"]);
  assert.ok(net.subscribed(CLIENT_RELAY, id), "listening before the URI is returned");
  provider.pair(invitation.uri);
  const comparison = await invitation.answer();
  assert.equal(comparison.sas, provider.sas(invitation.uri));
  assert.match(comparison.sas, /^\d{6}$/);
  assert.deepEqual(storage.log.slice(2), [`set pwc/invitation/${id}`], "the answer is saved before it is given");
  const pairing = await comparison.confirm(true);
  assert.deepEqual(storage.log.slice(3), [`set pwc/pairing/${id}`, "set pwc/index", `delete pwc/invitation/${id}`]);
  assert.deepEqual(storage.records(), [`pwc/pairing/${id}`]);
  assert.deepEqual(JSON.parse(storage.data.get("pwc/index")!), { invitation: [], pairing: [id] });
  assert.equal(pairing.id, id);
  assert.equal(pairing.clientId, "client-1");
  assert.equal(pairing.sessionId, "session-1");
  assert.equal(pairing.delegator, false);
  assert.deepEqual(pairing.provider, { id: "scripted", name: "Scripted wallet", version: "1.0" });
  provider.answer = (r) => (r.method === "wallet.list" ? { result: { wallets: [] } } : undefined);
  assert.deepEqual(await pairing.request("wallet.list", {}), { wallets: [] });
  assert.deepEqual(await pairing.listWallets(), { wallets: [] });
  assert.deepEqual(net.publishedBy(id), Array(2).fill(PROVIDER_RELAY), "requests go to the Provider's relays");
  assert.deepEqual(Object.getOwnPropertyNames(globalThis), globals);
  assert.ok([...storage.data.keys()].every((k) => k.startsWith("pwc/")));
  pairing.close();
});

test("R-01: an answer with a wrong secret is ignored", async (t) => {
  const net = new Network(t);
  const storage = new MemoryStorage();
  const provider = new ScriptedProvider(net);
  const impostor = new ScriptedProvider(net, ["wss://impostor.example"]);
  const invitation = await Invitation.start(storage, { name: "Test app", relays: [CLIENT_RELAY] });
  const wrong = "00".repeat(16);
  impostor.pair(invitation.uri, { secret: wrong });
  impostor.notify("remote.pairingRejected", { secret: wrong });
  provider.pair(invitation.uri);
  const comparison = await invitation.answer();
  assert.equal(comparison.sas, provider.sas(invitation.uri));
  const pairing = await comparison.confirm(true);
  await pairing.ping();
  assert.equal(provider.requests.length, 1);
  assert.equal(impostor.requests.length, 0);
  pairing.close();
});

test("R-02: of two remote.paired only the first is accepted and pinned", async (t) => {
  const net = new Network(t);
  const storage = new MemoryStorage();
  const first = new ScriptedProvider(net);
  const second = new ScriptedProvider(net, ["wss://second.example"]);
  const invitation = await Invitation.start(storage, { name: "Test app", relays: [CLIENT_RELAY] });
  first.pair(invitation.uri);
  second.pair(invitation.uri, { client_id: "other", session_id: "other" });
  const comparison = await invitation.answer();
  assert.equal(comparison.sas, first.sas(invitation.uri));
  const pairing = await comparison.confirm(true);
  assert.equal(pairing.clientId, "client-1");
  const events: unknown[] = [];
  pairing.onEvent((e) => events.push(e));
  second.notify("pwc.event", pwcEvent("wallet.locked"));
  first.notify("pwc.event", pwcEvent("wallet.unlocked"));
  await until(() => events.length > 0);
  assert.deepEqual(
    events.map((e: any) => e.event_type),
    ["wallet.unlocked"],
  );
  await pairing.ping();
  assert.equal(second.requests.length, 0);
  pairing.close();
});

test("R-04: confirm(false) discards the pairing and sends nothing", async (t) => {
  const net = new Network(t);
  const storage = new MemoryStorage();
  const provider = new ScriptedProvider(net);
  const invitation = await Invitation.start(storage, { name: "Test app", relays: [CLIENT_RELAY] });
  provider.pair(invitation.uri);
  const comparison = await invitation.answer();
  await assert.rejects(comparison.confirm(false), isClientError("sas_mismatch"));
  assert.deepEqual(storage.records(), []);
  assert.deepEqual(JSON.parse(storage.data.get("pwc/index")!), { invitation: [], pairing: [] });
  assert.deepEqual(net.publishedBy(invitation.id), []);
  assert.ok(net.sockets.every((s) => s.closed));
});

test("the wallet refuses the pairing: USER_REJECTED, and nothing is kept", async (t) => {
  const net = new Network(t);
  const storage = new MemoryStorage();
  const provider = new ScriptedProvider(net);
  const invitation = await Invitation.start(storage, { name: "Test app", relays: [CLIENT_RELAY] });
  provider.pair(invitation.uri, { pwc_version: "0.1.0" });
  const secret = new URLSearchParams(invitation.uri.split("?")[1]).get("secret");
  provider.notify("remote.pairingRejected", { secret });
  await assert.rejects(invitation.answer(), (e) => e instanceof PwcError && e.code === "USER_REJECTED");
  assert.deepEqual(storage.records(), []);
});

test("R-13: no answer in 30 seconds gives PROVIDER_UNAVAILABLE, retryable", async (t) => {
  const { provider, pairing } = await paired(t);
  t.mock.timers.enable({ apis: ["setTimeout", "Date"], now: Date.now() });
  provider.answer = () => undefined;
  let settled = false;
  const pending = pairing.request("wallet.list", {}).finally(() => (settled = true));
  await until(() => provider.requests.length === 1);
  t.mock.timers.tick(29_999);
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(settled, false);
  t.mock.timers.tick(1);
  await assert.rejects(pending, (e) => e instanceof PwcError && e.code === "PROVIDER_UNAVAILABLE" && e.retryable === true);
});

test("R-16: an answer to an invitation older than 10 minutes is not accepted", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout", "Date"], now: Date.now() });
  const net = new Network(t);
  const storage = new MemoryStorage();
  const provider = new ScriptedProvider(net);
  const invitation = await Invitation.start(storage, { name: "Test app", relays: [CLIENT_RELAY] });
  const answer = invitation.answer();
  t.mock.timers.tick(600_000);
  await assert.rejects(answer, isClientError("timeout"));
  provider.pair(invitation.uri);
  assert.deepEqual(storage.records(), []);
  const ended = await Invitation.start(storage, { name: "Test app", relays: [CLIENT_RELAY] });
  ended.close();
  t.mock.timers.tick(600_000);
  const { invitations } = await resume(storage);
  assert.equal(invitations.length, 0);
  assert.deepEqual(storage.records(), []);
});

test("R-17: after remote.relaysChanged the Client publishes to the new relays", async (t) => {
  const { net, storage, provider, pairing } = await paired(t);
  const moved = "wss://moved.example";
  provider.listen(moved);
  provider.notify("remote.relaysChanged", { relays: ["ws://relay.example"] });
  provider.notify("remote.relaysChanged", { relays: [moved] });
  await until(() => storage.record("pairing", pairing.id).paired.relays[0] === moved);
  const before = net.publishedBy(pairing.id).length;
  await pairing.ping();
  assert.deepEqual(net.publishedBy(pairing.id).slice(before), [moved]);
});

test("a storage that fails stops the step", async (t) => {
  const net = new Network(t);
  const storage = new MemoryStorage();
  const provider = new ScriptedProvider(net);
  const options = { name: "Test app", relays: [CLIENT_RELAY] };
  storage.fail = (op, key) => op === "set" && key.startsWith("pwc/invitation/");
  await assert.rejects(Invitation.start(storage, options), /the storage refused/);
  assert.equal(net.sockets.length, 0, "no URI and no connection");

  storage.fail = undefined;
  let invitation = await Invitation.start(storage, options);
  storage.fail = (op, key) => op === "set" && key.startsWith("pwc/invitation/");
  provider.pair(invitation.uri);
  await assert.rejects(invitation.answer(), /the storage refused/);

  storage.fail = undefined;
  invitation = await Invitation.start(storage, options);
  provider.pair(invitation.uri);
  const comparison = await invitation.answer();
  storage.fail = (op, key) => op === "set" && key.startsWith("pwc/pairing/");
  await assert.rejects(comparison.confirm(true), /the storage refused/);
  assert.equal(storage.record("pairing", invitation.id), undefined);

  storage.fail = undefined;
  invitation = await Invitation.start(storage, options);
  provider.pair(invitation.uri);
  const pairing = await (await invitation.answer()).confirm(true);
  storage.fail = (op) => op === "set";
  await assert.rejects(pairing.ping(), /the storage refused/);
  await assert.rejects(pairing.ping(), isClientError("closed"));
});

test("resume: an invitation and a pairing ended at each step continue from the storage", async (t) => {
  const net = new Network(t);
  const storage = new MemoryStorage();
  const provider = new ScriptedProvider(net);
  const started = await Invitation.start(storage, { name: "Test app", relays: [CLIENT_RELAY], delegator: false });
  const { id, uri } = started;
  started.close();

  let { invitations, pairings } = await resume(storage);
  assert.deepEqual([invitations.length, pairings.length], [1, 0]);
  assert.equal(invitations[0]!.uri, uri);
  await until(() => net.subscribed(CLIENT_RELAY, id), "the resumed invitation to listen");
  provider.pair(uri);
  const sas = (await invitations[0]!.answer()).sas;
  invitations[0]!.close();

  ({ invitations, pairings } = await resume(storage));
  assert.deepEqual([invitations.length, pairings.length], [1, 0]);
  const comparison = await invitations[0]!.answer();
  assert.equal(comparison.sas, sas);
  const pairing = await comparison.confirm(true);
  const events: any[] = [];
  pairing.onEvent((e) => events.push(e));
  provider.notify("pwc.event", pwcEvent("wallet.locked"));
  await until(() => events.length === 1);
  const delivered = provider.sent.at(-1)!;
  pairing.close();

  ({ invitations, pairings } = await resume(storage));
  assert.deepEqual([invitations.length, pairings.length], [0, 1]);
  const resumed: Pairing = pairings[0]!;
  assert.deepEqual([resumed.id, resumed.clientId, resumed.sessionId], [id, "client-1", "session-1"]);
  const after: any[] = [];
  resumed.onEvent((e) => after.push(e));
  await until(() => net.subscribed(CLIENT_RELAY, id), "the resumed pairing to listen");
  net.publish(CLIENT_RELAY, delivered);
  provider.notify("pwc.event", pwcEvent("wallet.unlocked"));
  await until(() => after.length > 0);
  assert.deepEqual(
    after.map((e) => e.event_type),
    ["wallet.unlocked"],
    "the event ids seen are kept",
  );
  await resumed.ping();
  resumed.close();
});

test("remote.ping, remote.updateRelays and remote.unpair", async (t) => {
  const { net, storage, provider, pairing } = await paired(t);
  await pairing.ping();
  assert.deepEqual(
    [provider.requests[0].method, provider.requests[0].params],
    ["remote.ping", {}],
  );

  const moved = "ws://127.0.0.1:4000";
  let pending: unknown;
  provider.answer = (r) => {
    if (r.method === "remote.updateRelays") {
      pending = storage.record("pairing", pairing.id).pending_relays;
      provider.clientRelays = r.params.relays;
    }
    return { result: {} };
  };
  await pairing.updateRelays([moved]);
  assert.deepEqual(pending, [moved], "saved before it is sent");
  const record = storage.record("pairing", pairing.id);
  assert.deepEqual([record.client_relays, record.pending_relays], [[moved], undefined]);
  assert.ok(net.sockets.filter((s) => s.url === CLIENT_RELAY).every((s) => s.closed));
  const events: any[] = [];
  pairing.onEvent((e) => events.push(e));
  provider.notify("pwc.event", pwcEvent("wallet.locked"));
  await until(() => events.length === 1);

  provider.answer = (r) => (r.method === "remote.updateRelays" ? { error: { code: 1000, message: "x", data: { code: "INVALID_ARGUMENT", message: "no" } } } : { result: {} });
  await assert.rejects(pairing.updateRelays(["wss://refused.example"]), (e) => e instanceof PwcError && e.code === "INVALID_ARGUMENT");
  assert.deepEqual(storage.record("pairing", pairing.id).client_relays, [moved]);
  assert.ok(net.sockets.filter((s) => s.url === "wss://refused.example").every((s) => s.closed));
  await assert.rejects(pairing.updateRelays(["ws://relay.example"]), isClientError("invalid_relay"));

  provider.answer = (r) => (r.method === "remote.unpair" ? { result: { unpaired: true } } : { result: {} });
  await pairing.unpair();
  assert.deepEqual(storage.records(), []);
  await assert.rejects(pairing.ping(), isClientError("closed"));
});

test("session.expired ends the pairing and deletes it from the storage", async (t) => {
  const { storage, provider, pairing } = await paired(t);
  const events: any[] = [];
  pairing.onEvent((e) => events.push(e));
  provider.notify("pwc.event", pwcEvent("session.expired", { session_id: "other" }));
  provider.notify("pwc.event", pwcEvent("session.expired", { session_id: "session-1" }));
  await until(() => events.length === 2);
  assert.deepEqual(storage.records(), []);
  await assert.rejects(pairing.ping(), isClientError("closed"));
});
