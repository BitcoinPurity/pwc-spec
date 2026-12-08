import { test, type TestContext } from "node:test";
import assert from "node:assert/strict";

import { ClientError, Invitation, PwcError, resume } from "../src/index.ts";
import { CLIENT_RELAY, MemoryStorage, Network, pwcEvent, ScriptedProvider, until } from "./scripted.ts";

const isClientError = (code: string) => (e: unknown) => e instanceof ClientError && e.code === code;
const shop = { kind: "web_origin", origin: "https://shop.example", private: false } as const;
const unauthenticated = { error: { code: 1000, message: "Unauthenticated", data: { code: "UNAUTHENTICATED", message: "unknown delegate_id" } } };

async function delegatorPairing(t: TestContext) {
  const net = new Network(t);
  const storage = new MemoryStorage();
  const provider = new ScriptedProvider(net);
  const invitation = await Invitation.start(storage, { name: "Extension", relays: [CLIENT_RELAY], delegator: true });
  assert.match(invitation.uri, /&delegator=1$/);
  provider.pair(invitation.uri, { delegator: true });
  const pairing = await (await invitation.answer()).confirm(true);
  t.after(() => pairing.close());
  assert.equal(pairing.delegator, true);
  let opened = 0;
  provider.answer = (r) => {
    if (r.method === "remote.openDelegate") {
      opened += 1;
      return { result: { delegate_id: `d${opened}`, client_id: `c${opened}`, session_id: `s${opened}` } };
    }
    if (r.method === "remote.delegated") {
      return { result: { echoed: r.params } };
    }
    return r.method === "remote.closeDelegate" ? { result: { closed: true } } : { result: {} };
  };
  return { net, storage, provider, pairing };
}

test("R-26: a delegator invitation answered without delegator: true gives not_delegator, sends remote.unpair and keeps nothing", async (t) => {
  const net = new Network(t);
  const storage = new MemoryStorage();
  const provider = new ScriptedProvider(net);
  provider.answer = (r) => (r.method === "remote.unpair" ? { result: { unpaired: true } } : undefined);
  const invitation = await Invitation.start(storage, { name: "Extension", relays: [CLIENT_RELAY], delegator: true });
  provider.pair(invitation.uri);
  await assert.rejects(invitation.answer(), isClientError("not_delegator"));
  assert.deepEqual(
    provider.requests.map((r) => r.method),
    ["remote.unpair"],
  );
  assert.deepEqual(storage.records(), []);
  assert.deepEqual(JSON.parse(storage.data.get("pwc/index")!), { invitation: [], pairing: [] });
  assert.ok(net.sockets.every((s) => s.closed));
});

test("an ordinary pairing is no delegator and opens no delegated session", async (t) => {
  const net = new Network(t);
  const provider = new ScriptedProvider(net);
  const invitation = await Invitation.start(new MemoryStorage(), { name: "App", relays: [CLIENT_RELAY] });
  provider.pair(invitation.uri, { delegator: true });
  const pairing = await (await invitation.answer()).confirm(true);
  assert.equal(pairing.delegator, false);
  await assert.rejects(pairing.openDelegate(shop), isClientError("not_delegator"));
  assert.equal(provider.requests.length, 0);
  pairing.close();
});

test("openDelegate, delegated, closeDelegate and delegated events; open delegated sessions are kept and resumed", async (t) => {
  const { storage, provider, pairing } = await delegatorPairing(t);
  const opened = await pairing.openDelegate(shop);
  assert.deepEqual(opened, { delegateId: "d1", clientId: "c1", sessionId: "s1" });
  assert.deepEqual(
    [provider.requests[0].method, provider.requests[0].params],
    ["remote.openDelegate", { principal: shop }],
  );
  assert.deepEqual(
    storage.record("pairing", pairing.id).delegates,
    { d1: { client_id: "c1", session_id: "s1", principal: shop } },
    "saved before the delegate_id is returned",
  );
  const incognito = { ...shop, origin: "https://other.example", private: true };
  await pairing.openDelegate(incognito);
  assert.deepEqual(await pairing.delegated("d1", "wallet.list", { a: 1 }), {
    echoed: { delegate_id: "d1", method: "wallet.list", params: { a: 1 } },
  });

  const delegated: [string, string][] = [];
  const own: unknown[] = [];
  pairing.onDelegatedEvent((id, e) => delegated.push([id, e.event_type]));
  pairing.onEvent((e) => own.push(e));
  provider.notify("remote.delegatedEvent", { delegate_id: "unknown", event: pwcEvent("wallet.locked") });
  provider.notify("remote.delegatedEvent", { delegate_id: "d2", event: pwcEvent("wallet.locked") });
  await until(() => delegated.length === 1);
  assert.deepEqual(delegated, [["d2", "wallet.locked"]]);
  assert.deepEqual(own, []);

  await pairing.closeDelegate("d1");
  assert.deepEqual(provider.requests.at(-1).params, { delegate_id: "d1" });
  assert.deepEqual(Object.keys(storage.record("pairing", pairing.id).delegates), ["d2"]);
  pairing.close();

  const { pairings } = await resume(storage);
  const resumed = pairings[0]!;
  assert.deepEqual(resumed.delegates, [{ delegateId: "d2", clientId: "c2", sessionId: "s2", principal: incognito }]);
  const after: [string, string][] = [];
  resumed.onDelegatedEvent((id, e) => after.push([id, e.event_type]));
  await until(() => provider.net.subscribed(CLIENT_RELAY, resumed.id));
  provider.notify("remote.delegatedEvent", { delegate_id: "d2", event: pwcEvent("session.expired", { session_id: "s2" }) });
  await until(() => after.length === 1);
  assert.deepEqual(after, [["d2", "session.expired"]]);
  assert.deepEqual(resumed.delegates, []);
  assert.deepEqual(storage.record("pairing", resumed.id).delegates, {});
  resumed.close();
});

test("UNAUTHENTICATED for a delegate_id is reported, and the session is forgotten", async (t) => {
  const { storage, provider, pairing } = await delegatorPairing(t);
  await pairing.openDelegate(shop);
  await pairing.openDelegate(shop);
  provider.answer = () => unauthenticated;
  await assert.rejects(pairing.delegated("d1", "wallet.list"), (e) => e instanceof PwcError && e.code === "UNAUTHENTICATED");
  await assert.rejects(pairing.closeDelegate("d2"), (e) => e instanceof PwcError && e.code === "UNAUTHENTICATED");
  assert.deepEqual(pairing.delegates, []);
  assert.deepEqual(storage.record("pairing", pairing.id).delegates, {});
});
