import { test } from "node:test";
import assert from "node:assert/strict";
import { rmSync } from "node:fs";

import { defaultConfig, MemoryBackend, PairingPrompt, Provider } from "../src/index.ts";
import { Harness, serve, tempDir } from "./harness.ts";
import { errorCode, LocalClient, sleep } from "./local-client.ts";

function harness(t: { after: (f: () => Promise<void>) => void }, config = defaultConfig()): Harness {
  const h = Harness.start(config);
  t.after(() => h.close());
  return h;
}

test("an approved pairing prompt carries the claims and the peer", async (t) => {
  const h = harness(t);
  const c = await h.connect();
  await c.hello();
  const id = c.sendRequest("local.pair", {
    client_name: "Example Trader",
    client_description: "Trades",
    pairing_code: "482913",
  });
  const p = await h.nextPrompt(PairingPrompt);
  const r = p.request();
  assert.equal(r.claimedName, "Example Trader");
  assert.equal(r.claimedDescription, "Trades");
  assert.equal(r.pairingCode, "482913");
  assert.equal(r.peer.pid, process.pid);
  assert.ok(r.peer.executable);
  const text = String(p);
  assert.ok(text.includes("Example Trader") && text.includes("unverified"), text);
  assert.ok(text.includes("482913") && text.includes(String(process.pid)), text);
  assert.equal(p.isWithdrawn(), false);
  p.approve();
  assert.throws(() => p.approve(), /already answered/);
  const result = (await c.response(id)).result;
  const clientId: string = result.client_id;
  assert.ok(clientId.startsWith("cl-"));
  assert.equal((await c.ok("session.getInfo", {})).client_id, clientId);
  const clients = h.provider.pairedClients();
  assert.equal(clients.length, 1);
  const pc = clients[0]!;
  assert.equal(pc.clientId, clientId);
  assert.equal(pc.claimedName, "Example Trader");
  assert.equal(pc.claimedDescription, "Trades");
  assert.deepEqual(pc.peer, r.peer);
  assert.equal(pc.remote, null);
  assert.equal(pc.isDelegator, false);
  assert.ok(Math.abs(Date.now() - pc.pairedAt.getTime()) < 60_000);
  assert.ok(pc.lastConnectedAt instanceof Date);
  (await h.login(clientId, Buffer.from(result.client_secret, "hex"))).close();
});

test("a rejected pairing", async (t) => {
  const h = harness(t);
  const c = await h.connect();
  await c.hello();
  const id = c.sendRequest("local.pair", { client_name: "App", pairing_code: "111111" });
  const p = await h.nextPrompt(PairingPrompt);
  p.reject();
  assert.throws(() => p.reject(), /already answered/);
  assert.equal(errorCode(await c.response(id)), "USER_REJECTED");
  assert.deepEqual(h.provider.pairedClients(), []);
});

test("the prompt is withdrawn when the connection closes", async (t) => {
  const h = harness(t);
  const c = await h.connect();
  await c.hello();
  c.sendRequest("local.pair", { client_name: "App", pairing_code: "111111" });
  const p = await h.nextPrompt(PairingPrompt);
  c.close();
  const deadline = Date.now() + 5000;
  while (!p.isWithdrawn()) {
    assert.ok(Date.now() < deadline, "prompt withdrawn");
    await sleep(10);
  }
  p.approve();
  assert.deepEqual(h.provider.pairedClients(), []);
});

test("an unanswered prompt expires", async (t) => {
  const h = harness(t, { ...defaultConfig(), pairingTimeoutMs: 200 });
  const c = await h.connect();
  await c.hello();
  const id = c.sendRequest("local.pair", { client_name: "App", pairing_code: "111111" });
  const p = await h.nextPrompt(PairingPrompt);
  assert.equal(errorCode(await c.response(id)), "OPERATION_EXPIRED");
  assert.equal(p.isWithdrawn(), true);
});

for (const [name, handler] of [
  [
    "a throwing handler",
    () => {
      throw new Error("handler failed");
    },
  ],
  ["a handler whose Promise rejects", () => Promise.reject(new Error("handler failed"))],
] as const) {
  test(`${name} refuses the prompt`, async (t) => {
    const memory = MemoryBackend.demo();
    const provider = Provider.create(memory, defaultConfig(), handler);
    const tmp = tempDir();
    const server = serve(provider, tmp);
    const errors: unknown[] = [];
    t.mock.method(console, "error", (...args: unknown[]) => errors.push(...args));
    t.after(async () => {
      await server.close();
      provider.close();
      memory.close();
      rmSync(tmp, { recursive: true, force: true });
    });
    const c = await LocalClient.connect(server.path());
    t.after(() => c.close());
    await c.hello();
    assert.equal(await c.fails("local.pair", { client_name: "App", pairing_code: "111111" }), "USER_REJECTED");
    assert.ok(errors.some((e) => e instanceof Error && e.message === "handler failed"), String(errors));
  });
}

test("unpairing closes the connections and forgets the Client", async (t) => {
  const h = harness(t);
  const p = await h.pair();
  const second = await h.login(p.clientId, p.secret);
  h.provider.unpairClient(p.clientId);
  assert.ok(await p.client.closed());
  assert.ok(await second.closed());
  assert.deepEqual(h.provider.pairedClients(), []);
  const again = await h.connect();
  assert.equal(errorCode(await again.authenticate(await again.hello(), p.clientId, p.secret)), "UNAUTHENTICATED");
});
