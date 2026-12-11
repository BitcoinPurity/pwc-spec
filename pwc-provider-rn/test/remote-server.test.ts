import { test } from "node:test";
import assert from "node:assert/strict";

import { Provider, RemoteError, RemoteServer } from "../src/api.ts";
import { pair, settled, whenAnswered, type Call } from "./client.ts";
import { provider, type T } from "./harness.ts";
import { relay } from "./relay.ts";

/** A pairing URI whose Client listens on a relay that does not exist. */
const UNREACHABLE =
  "pwc-remote://79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798" +
  "?v=1&secret=000102030405060708090a0b0c0d0e0f&relay=wss%3A%2F%2Frelay.example&name=App";

function server(t: T, p: Provider, relays: string[], providerId?: string): RemoteServer {
  const s = RemoteServer.start(p, { relays, providerId });
  t.after(() => s.close());
  return s;
}

test("pairs a Client and serves it until it unpairs", async (t) => {
  const url = await relay(t);
  const { provider: p, prompts } = provider(t);
  const s = server(t, p, [url]);
  const { pairing, client, prompt } = await pair(t, s, prompts, url, { name: "Shop app" });
  assert.equal(prompt.claimedName, "Shop app");
  assert.deepEqual(prompt.relays, [url]);
  assert.match(prompt.sas, /^[0-9]{6}$/);
  assert.equal(client.claimedName, "Shop app");
  assert.equal(client.claimedDescription, undefined);
  assert.deepEqual(client.remote, { clientKey: prompt.clientKey, relays: [url] });
  assert.equal(client.isDelegator, false);
  assert.ok(client.pairedAt instanceof Date && client.lastConnectedAt instanceof Date);
  assert.equal(client.clientId, pairing.clientId);
  assert.deepEqual(p.pairedClients(), [client]);
  assert.equal(pairing.provider.id, "pwc-provider");
  assert.equal(pairing.provider.name, "PWC Provider");
  await pairing.ping();
  await pairing.unpair();
  assert.deepEqual(p.pairedClients(), []);
});

test("the provider identifier and name are those of the server and the configuration", async (t) => {
  const url = await relay(t);
  const { provider: p, prompts } = provider(t, { config: { providerName: "RN wallet" } });
  const s = server(t, p, [url], "rn-wallet");
  const { pairing } = await pair(t, s, prompts, url);
  assert.equal(pairing.provider.id, "rn-wallet");
  assert.equal(pairing.provider.name, "RN wallet");
  const caps: any = await pairing.request("pwc.getCapabilities", {});
  assert.equal(caps.provider.name, "RN wallet");
});

test("a refused pairing is reported to both sides", async (t) => {
  const url = await relay(t);
  const { provider: p, prompts } = provider(t);
  const s = server(t, p, [url]);
  const { Invitation } = await import("../../pwc-client-js/src/index.ts");
  const { MemoryStorage } = await import("./client.ts");
  const invitation = await Invitation.start(new MemoryStorage(), { name: "Refused app", relays: [url] });
  t.after(() => invitation.close());
  const answered = invitation.answer();
  const paired = s.pair(invitation.uri);
  (await prompts.next("remotePairing")).reject();
  await assert.rejects(paired, (e) => e instanceof RemoteError && e.kind === "REFUSED" && e.name === "RemoteError");
  await assert.rejects(answered, (e: any) => e.code === "USER_REJECTED");
  assert.deepEqual(p.pairedClients(), []);
});

test("a restored Provider keeps the pairings and the grants", async (t) => {
  const url = await relay(t);
  const first = provider(t);
  const s = server(t, first.provider, [url]);
  const { pairing, client } = await pair(t, s, first.prompts, url);
  const call: Call = (m, params) => pairing.request(m, params);
  const op = await call("session.requestPermissions", { scopes: ["wallets:read"], idempotency_key: "w-1" });
  const prompt = await first.prompts.next("permission");
  prompt.grant({ network: "regtest", scopes: prompt.scopes, walletIds: ["w-regtest-main"], accountIds: [] });
  assert.equal((await settled(call, op)).state, "completed");
  const state = first.provider.saveState();
  s.close();
  first.provider.close();

  const again = provider(t, { state });
  assert.deepEqual(again.provider.pairedClients(), [{ ...client, lastConnectedAt: again.provider.pairedClients()[0]!.lastConnectedAt }]);
  assert.deepEqual(
    again.provider.grants().map((g) => [g.clientId, g.network, g.scopes, g.walletIds, g.status]),
    [[client.clientId, "regtest", ["wallets:read"], ["w-regtest-main"], "active"]],
  );
  server(t, again.provider, [url]);
  const wallets = await whenAnswered(call, "wallet.list");
  assert.deepEqual(
    wallets.wallets.map((w: any) => w.wallet_id),
    ["w-regtest-main"],
  );
});

test("invalid relays and URIs are refused", async (t) => {
  const { provider: p } = provider(t);
  for (const relays of [["http://relay.example"], ["ws://relay.example"], []]) {
    assert.throws(
      () => RemoteServer.start(p, { relays }),
      (e) => e instanceof RemoteError && e.kind === "INVALID_RELAY",
    );
  }
  const s = RemoteServer.start(p, { relays: ["wss://relay.example"], providerId: "other-id" });
  await assert.rejects(s.pair("pwc-remote://nobody"), (e) => e instanceof RemoteError && e.kind === "INVALID_URI");
  s.close();
  s.close();
  await assert.rejects(s.pair("pwc-remote://nobody"), (e) => e instanceof Error && e.message === "closed");
});

test("close ends a pairing that waits for the User", async (t) => {
  const { provider: p, prompts } = provider(t);
  const s = RemoteServer.start(p, { relays: ["wss://relay.example"] });
  const pairing = s.pair(UNREACHABLE);
  const prompt = await prompts.next("remotePairing");
  assert.deepEqual(prompt.relays, ["wss://relay.example"]);
  s.close();
  await assert.rejects(pairing, (e) => !(e instanceof RemoteError) && e instanceof Error && e.message === "closed");
  assert.equal(prompt.isWithdrawn(), true);
  prompt.approve();
  assert.deepEqual(p.pairedClients(), []);
});

test("a pairing prompt not answered in time is withdrawn", async (t) => {
  const { provider: p, prompts } = provider(t, { config: { pairingTimeoutMs: 200 } });
  const s = server(t, p, ["wss://relay.example"]);
  const pairing = s.pair(UNREACHABLE);
  const prompt = await prompts.next("remotePairing");
  await assert.rejects(pairing, (e) => e instanceof RemoteError && e.kind === "EXPIRED");
  assert.equal(prompt.isWithdrawn(), true);
});

test("a closed Provider cannot be served", (t) => {
  const { provider: p } = provider(t);
  p.close();
  assert.throws(
    () => RemoteServer.start(p, { relays: ["wss://relay.example"] }),
    (e) => e instanceof Error && e.message === "closed",
  );
});
