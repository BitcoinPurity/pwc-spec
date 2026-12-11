import { before, test } from "node:test";
import assert from "node:assert/strict";

import {
  defaultConfig,
  LoopbackRelay,
  MemoryBackend,
  PermissionPrompt,
  Provider,
  RemoteError,
  RemotePairingPrompt,
  RemoteServer,
  type Config,
  type GrantChoice,
  type PermissionRequest,
  type Prompt,
} from "../src/index.ts";
import { nextPrompt } from "./harness.ts";
import { Queue } from "./local-client.ts";
import { buildPeer, Peer } from "./peer.ts";

before(buildPeer);

type T = { after: (f: () => unknown) => void };

function provider(t: T, config: Config = defaultConfig()) {
  const memory = MemoryBackend.demo();
  const prompts = new Queue<Prompt>();
  const p = Provider.create(memory, config, (prompt) => prompts.push(prompt));
  t.after(() => {
    p.close();
    memory.close();
  });
  return { memory, prompts, provider: p };
}

async function peer(t: T, ...options: string[]): Promise<Peer> {
  const p = await Peer.start(...options);
  t.after(() => p.close());
  return p;
}

async function relay(t: T): Promise<LoopbackRelay> {
  const r = await LoopbackRelay.start(0);
  t.after(() => r.close());
  return r;
}

function server(t: T, p: Provider, relays: string[]): RemoteServer {
  const s = RemoteServer.start(p, relays);
  t.after(() => s.close());
  return s;
}

/** What the User of the tests grants: what was asked, on every regtest wallet. */
function asRequested(memory: MemoryBackend, r: PermissionRequest): GrantChoice {
  const walletIds = memory
    .wallets()
    .filter((w) => w.network === "regtest")
    .map((w) => w.walletId);
  return {
    network: "regtest",
    scopes: r.scopes,
    walletIds,
    accountIds: [],
    expiresAt: r.expiresAt,
    constraints: r.constraints,
  };
}

test("pairs, shows the SAS and serves the Client until it unpairs", async (t) => {
  const pr = await peer(t);
  const { provider: p, prompts } = provider(t);
  const s = server(t, p, [pr.relay]);
  const pairing = s.pair(pr.uri);
  const prompt = await nextPrompt(prompts, RemotePairingPrompt, 10_000);
  const r = prompt.request();
  assert.equal(r.claimedName, "Remote test client");
  assert.deepEqual(r.relays, [pr.relay]);
  assert.match(r.sas, /^[0-9]{6}$/);
  assert.ok(pr.uri.startsWith(`pwc-remote://${r.clientKey}?`), r.clientKey);
  assert.ok(String(prompt).includes(r.sas) && String(prompt).includes("unverified"));
  assert.equal(prompt.isDelegator(), false);
  prompt.approve();
  const client = await pairing;
  assert.equal(client.claimedName, "Remote test client");
  assert.deepEqual(client.remote, { clientKey: r.clientKey, relays: r.relays });
  assert.equal(client.peer.pid, null);
  assert.deepEqual(
    p.pairedClients().map((c) => c.clientId),
    [client.clientId],
  );
  // The Client shows the same code, is answered, and then ends the pairing itself.
  assert.equal((await pr.next()).sas, r.sas);
  assert.equal((await pr.next()).session.client_id, client.clientId);
  assert.equal((await pr.next()).done, true);
  assert.deepEqual(p.pairedClients(), []);
});

test("a refused pairing is reported to the Client", async (t) => {
  const pr = await peer(t, "--expect-refusal");
  const { provider: p, prompts } = provider(t);
  const s = server(t, p, [pr.relay]);
  const pairing = s.pair(pr.uri);
  (await nextPrompt(prompts, RemotePairingPrompt, 10_000)).reject();
  await assert.rejects(pairing, (e) => e instanceof RemoteError && e.kind === "REFUSED");
  assert.equal((await pr.next()).rejected, true);
  assert.deepEqual(p.pairedClients(), []);
});

test("a delegator pairs through a loopback relay, and the wallet manages its origins", async (t) => {
  const config = { ...defaultConfig(), delegation: true };
  const r = await relay(t);
  const pr = await peer(t, "--delegator", "--relay", r.url());
  const { provider: p, prompts, memory } = provider(t, config);
  const s = server(t, p, [r.url()]);
  const pairing = s.pair(pr.uri);
  const prompt = await nextPrompt(prompts, RemotePairingPrompt, 10_000);
  assert.equal(prompt.isDelegator(), true);
  assert.ok(String(prompt).includes("on behalf of websites"), String(prompt));
  prompt.approve();
  const delegator = await pairing;
  assert.equal(delegator.isDelegator, true);
  assert.equal((await pr.next()).sas, prompt.request().sas);

  // The delegator asks for a permission on behalf of a website.
  const delegated: string = (await pr.next()).delegate.client_id;
  const permission = await nextPrompt(prompts, PermissionPrompt, 10_000);
  const requester = permission.request().requester;
  assert.equal(requester.clientId, delegated);
  assert.deepEqual(requester.delegation, {
    origin: "https://shop.example",
    isPrivate: false,
    viaClientId: delegator.clientId,
    viaName: "Remote test client",
  });
  assert.ok(String(permission).includes("https://shop.example"), String(permission));
  permission.grant(asRequested(memory, permission.request()));
  assert.equal((await pr.next()).operation.state, "completed");
  assert.equal((await pr.next()).done, true);

  // The wallet lists the origin, revokes it, and keeps the delegator.
  assert.deepEqual(p.delegatedPrincipals(delegator.clientId), [
    { clientId: delegated, origin: "https://shop.example", isPrivate: false },
  ]);
  assert.deepEqual(p.delegatedPrincipals(delegated), []);
  assert.deepEqual(
    p.pairedClients().map((c) => c.clientId),
    [delegator.clientId],
  );
  assert.ok(p.grants().some((g) => g.clientId === delegated));
  assert.equal(p.revokeDelegated(delegated), true);
  assert.deepEqual(p.delegatedPrincipals(delegator.clientId), []);
  assert.ok(!p.grants().some((g) => g.clientId === delegated));
  assert.equal(p.revokeDelegated(delegated), false);
  assert.equal(p.revokeDelegated(delegator.clientId), false);
  assert.equal(p.pairedClients()[0]!.isDelegator, true);
});

test("a delegator is refused without a prompt when delegation is off", async (t) => {
  const r = await relay(t);
  const pr = await peer(t, "--delegator", "--expect-refusal", "--relay", r.url());
  const { provider: p, prompts } = provider(t);
  const s = server(t, p, [r.url()]);
  assert.equal(defaultConfig().delegation, false);
  await assert.rejects(s.pair(pr.uri), (e) => e instanceof RemoteError && e.kind === "DELEGATION_DISABLED");
  assert.equal((await pr.next()).rejected, true);
  assert.equal(await prompts.poll(0), undefined);
  assert.deepEqual(p.pairedClients(), []);
});

test("an ordinary pairing is not a delegator", async (t) => {
  const r = await relay(t);
  const pr = await peer(t, "--relay", r.url());
  const { provider: p, prompts } = provider(t, { ...defaultConfig(), delegation: true });
  const s = server(t, p, [r.url()]);
  const pairing = s.pair(pr.uri);
  const prompt = await nextPrompt(prompts, RemotePairingPrompt, 10_000);
  assert.equal(prompt.isDelegator(), false);
  prompt.approve();
  const client = await pairing;
  assert.equal(client.isDelegator, false);
  assert.deepEqual(p.delegatedPrincipals(client.clientId), []);
  assert.ok("sas" in (await pr.next()));
});

test("invalid relays and URIs are refused", async (t) => {
  const { provider: p } = provider(t);
  assert.throws(
    () => RemoteServer.start(p, ["http://relay.example"]),
    (e) => e instanceof RemoteError && e.kind === "INVALID_RELAY",
  );
  assert.throws(
    () => RemoteServer.start(p, ["ws://relay.example"]),
    (e) => e instanceof RemoteError && e.kind === "INVALID_RELAY",
  );
  const s = RemoteServer.start(p, ["wss://relay.example"], { providerId: "other-id" });
  await assert.rejects(s.pair("pwc-remote://nobody"), (e) => e instanceof RemoteError && e.kind === "INVALID_URI");
  await s.close();
  await assert.rejects(s.pair("pwc-remote://nobody"), /closed/);
});

test("close ends a pairing that waits for the User", async (t) => {
  const uri =
    "pwc-remote://79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798" +
    "?v=1&secret=000102030405060708090a0b0c0d0e0f&relay=wss%3A%2F%2Frelay.example&name=App";
  const { provider: p, prompts } = provider(t);
  const s = RemoteServer.start(p, ["wss://relay.example"]);
  const pairing = s.pair(uri);
  const prompt = await nextPrompt(prompts, RemotePairingPrompt, 10_000);
  assert.deepEqual(prompt.request().relays, ["wss://relay.example"]);
  await s.close();
  await assert.rejects(pairing, (e) => !(e instanceof RemoteError) && /closed/.test(String(e)));
  assert.equal(prompt.isWithdrawn(), true);
  assert.deepEqual(p.pairedClients(), []);
});
