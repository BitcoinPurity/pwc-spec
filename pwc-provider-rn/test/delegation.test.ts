import { test } from "node:test";
import assert from "node:assert/strict";

import { Invitation } from "../../pwc-client-js/src/index.ts";
import { RemoteError, RemoteServer } from "../src/api.ts";
import { MemoryStorage, pair, settled, type Call } from "./client.ts";
import { provider, type T } from "./harness.ts";
import { relay } from "./relay.ts";

async function served(t: T, delegation: boolean) {
  const url = await relay(t);
  const h = provider(t, { config: { delegation } });
  const server = RemoteServer.start(h.provider, { relays: [url] });
  t.after(() => server.close());
  return { ...h, server, url };
}

test("a delegator acts for two websites, which the wallet lists and revokes", async (t) => {
  const { provider: p, prompts, server, url } = await served(t, true);
  const { pairing, client, prompt } = await pair(t, server, prompts, url, { name: "Browser extension", delegator: true });
  assert.equal(prompt.isDelegator, true);
  assert.ok(String(prompt).includes("on behalf of websites"), String(prompt));
  assert.equal(client.isDelegator, true);
  assert.equal(pairing.delegator, true);

  const shop = await pairing.openDelegate({ kind: "web_origin", origin: "https://shop.example", private: false });
  const news = await pairing.openDelegate({ kind: "web_origin", origin: "https://news.example", private: true });
  const as =
    (delegateId: string): Call =>
    (m, params) =>
      pairing.delegated(delegateId, m, params);
  for (const [site, origin, isPrivate, key] of [
    [shop, "https://shop.example", false, "shop-1"],
    [news, "https://news.example", true, "news-1"],
  ] as const) {
    const call = as(site.delegateId);
    const op = await call("session.requestPermissions", { scopes: ["wallets:read"], idempotency_key: key });
    const permission = await prompts.next("permission");
    assert.equal(permission.requester.clientId, site.clientId);
    assert.deepEqual(permission.requester.delegation, {
      origin,
      isPrivate,
      viaClientId: client.clientId,
      viaName: "Browser extension",
    });
    assert.ok(String(permission).includes(origin), String(permission));
    permission.grant({ network: "regtest", scopes: ["wallets:read"], walletIds: ["w-regtest-main"], accountIds: [] });
    assert.equal((await settled(call, op)).state, "completed");
    assert.equal((await call("wallet.list", {})).wallets.length, 1);
  }

  const byOrigin = (a: { origin: string }, b: { origin: string }) => a.origin.localeCompare(b.origin);
  assert.deepEqual(p.delegatedPrincipals(client.clientId).sort(byOrigin), [
    { clientId: news.clientId, origin: "https://news.example", isPrivate: true },
    { clientId: shop.clientId, origin: "https://shop.example", isPrivate: false },
  ]);
  assert.deepEqual(p.delegatedPrincipals(shop.clientId), []);
  assert.deepEqual(
    p.pairedClients().map((c) => c.clientId),
    [client.clientId],
  );
  const holders = () => p.grants().filter((g) => g.status === "active").map((g) => g.clientId);
  assert.deepEqual(holders().sort(), [news.clientId, shop.clientId].sort());

  assert.equal(p.revokeDelegated(shop.clientId), true);
  assert.deepEqual(
    p.delegatedPrincipals(client.clientId).map((d) => d.origin),
    ["https://news.example"],
  );
  assert.deepEqual(holders(), [news.clientId]);
  assert.equal(p.revokeDelegated(shop.clientId), false);
  assert.equal(p.revokeDelegated(client.clientId), false);

  p.unpairClient(client.clientId);
  assert.deepEqual(p.pairedClients(), []);
  assert.deepEqual(p.delegatedPrincipals(client.clientId), []);
  assert.deepEqual(holders(), []);
});

test("an ordinary Client is not a delegator", async (t) => {
  const { provider: p, prompts, server, url } = await served(t, true);
  const { client, prompt } = await pair(t, server, prompts, url);
  assert.equal(prompt.isDelegator, false);
  assert.equal(client.isDelegator, false);
  assert.deepEqual(p.delegatedPrincipals(client.clientId), []);
});

test("a delegator is refused without a prompt when delegation is off", async (t) => {
  const { provider: p, prompts, server, url } = await served(t, false);
  const invitation = await Invitation.start(new MemoryStorage(), { name: "Extension", relays: [url], delegator: true });
  t.after(() => invitation.close());
  invitation.answer().catch(() => {});
  await assert.rejects(server.pair(invitation.uri), (e) => e instanceof RemoteError && e.kind === "DELEGATION_DISABLED");
  assert.deepEqual(prompts.delivered, []);
  assert.deepEqual(p.pairedClients(), []);
});
