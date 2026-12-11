import { test } from "node:test";
import assert from "node:assert/strict";

import { defaultConfig, PwcError, type WalletInfo } from "../src/index.ts";
import { ForwardingBackend } from "./forwarding-backend.ts";
import { Harness } from "./harness.ts";

const WPKH = "a-regtest-wpkh";
const READ_SCOPES = [
  "wallets:read",
  "balances:read",
  "addresses:read",
  "addresses:create",
  "transactions:read",
  "utxos:read",
];

type T = { after: (f: () => Promise<void>) => void; mock: { method: Function } };

function dropTimes(n: any): any {
  if (Array.isArray(n)) {
    return n.map(dropTimes);
  }
  if (n && typeof n === "object") {
    return Object.fromEntries(
      Object.entries(n)
        .filter(([k]) => !k.endsWith("_at"))
        .map(([k, v]) => [k, dropTimes(v)]),
    );
  }
  return n;
}

/** Every read method, with timestamps removed from the answers. */
async function readEverything(h: Harness): Promise<unknown[]> {
  const c = (await h.client(...READ_SCOPES)).client;
  const out = [
    await c.ok("wallet.list", {}),
    await c.ok("account.list", { wallet_id: "w-regtest-main" }),
    await c.ok("account.getBalance", { account_id: WPKH }),
    await c.ok("address.getReceiveAddress", { account_id: WPKH }),
    await c.ok("address.create", { account_id: WPKH, label: "Invoice 7", idempotency_key: "a-1" }),
    await c.ok("address.list", { account_id: WPKH }),
  ];
  const utxos = await c.ok("utxo.list", { account_id: WPKH });
  out.push(utxos, await c.ok("transaction.list", { account_id: WPKH }));
  out.push(await c.ok("transaction.get", { account_id: WPKH, txid: utxos.utxos[0].txid }));
  return out.map(dropTimes);
}

function forwarding(t: T, async = false): { h: Harness; js: ForwardingBackend; errors: unknown[] } {
  let js: ForwardingBackend | undefined;
  const h = Harness.start(defaultConfig(), (m) => (js = new ForwardingBackend(m, async)));
  t.after(() => h.close());
  const errors: unknown[] = [];
  t.mock.method(console, "error", (...args: unknown[]) => errors.push(...args));
  return { h, js: js!, errors };
}

for (const async of [false, true]) {
  test(`read methods answer as with the in-memory backend (${async ? "asynchronous" : "synchronous"})`, async (t) => {
    const direct = Harness.start();
    let expected;
    try {
      expected = await readEverything(direct);
    } finally {
      await direct.close();
    }
    const { h, js } = forwarding(t, async);
    assert.deepEqual(await readEverything(h), expected);
    for (const m of ["wallets", "account", "balance", "receiveAddress", "createAddress", "addresses", "utxos", "transactions"]) {
      assert.ok(js.called.has(m), `${m} of ${[...js.called]}`);
    }
  });
}

test("a PwcError becomes the request's error", async (t) => {
  for (const async of [false, true]) {
    const { h, js } = forwarding(t, async);
    const c = (await h.client(...READ_SCOPES)).client;
    js.failures.set("balance", new PwcError("SYNC_INCOMPLETE", "Still syncing", { progress: 0.5 }, true));
    const e = (await c.call("account.getBalance", { account_id: WPKH })).error.data;
    assert.equal(e.code, "SYNC_INCOMPLETE");
    assert.equal(e.message, "Still syncing");
    assert.deepEqual(e.details, { progress: 0.5 });
    assert.equal(e.retryable, true);
  }
});

test("notify from inside a backend method", async (t) => {
  const { h, js } = forwarding(t);
  const c = (await h.client("balances:read", "events:read")).client;
  js.onBalance = () => h.provider.notify({ type: "account.balanceChanged", accountId: WPKH });
  await c.ok("account.getBalance", { account_id: WPKH });
  assert.equal((await c.nextEvent()).event_type, "account.balanceChanged");
});

test("other exceptions give INTERNAL_ERROR and are printed", async (t) => {
  for (const async of [false, true]) {
    const { h, js, errors } = forwarding(t, async);
    const c = (await h.client(...READ_SCOPES)).client;
    const bug = new Error("backend bug");
    js.failures.set("utxos", bug);
    assert.equal(await c.fails("utxo.list", { account_id: WPKH }), "INTERNAL_ERROR");
    assert.ok(errors.includes(bug), String(errors));
    js.failures.clear();
    await c.ok("utxo.list", { account_id: WPKH });
  }
});

test("a failing inventory reads as empty", async (t) => {
  const { h, js } = forwarding(t);
  const c = (await h.client(...READ_SCOPES)).client;
  js.failures.set("wallets", new Error("backend bug"));
  assert.deepEqual((await c.ok("wallet.list", {})).wallets, []);
});

test("an invalid value gives INTERNAL_ERROR and is printed", async (t) => {
  const { h, js, errors } = forwarding(t);
  const c = (await h.client(...READ_SCOPES)).client;
  js.balance = () => ({ accountId: WPKH }) as never;
  assert.equal(await c.fails("account.getBalance", { account_id: WPKH }), "INTERNAL_ERROR");
  assert.ok(errors.some((e) => String(e).includes("balance")), String(errors));
  js.receiveAddress = () => ({ ...h.memory.receiveAddress(WPKH), address: "" });
  assert.equal(await c.fails("address.getReceiveAddress", { account_id: WPKH }), "INTERNAL_ERROR");
});

test("wallet is optional, and used when present", async (t) => {
  const { h, js } = forwarding(t);
  const c = (await h.client(...READ_SCOPES)).client;
  const balance = await c.ok("account.getBalance", { account_id: WPKH });
  assert.equal(balance.balance?.account_id ?? balance.account_id, WPKH);
  const asked: string[] = [];
  Object.assign(js, {
    wallet: (id: string): WalletInfo | null => {
      asked.push(id);
      return null;
    },
  });
  // The account's wallet is looked up after the account; without it, the account is not found.
  assert.equal(await c.fails("account.getBalance", { account_id: WPKH }), "ACCOUNT_NOT_FOUND");
  assert.ok(asked.includes("w-regtest-main"), String(asked));
});
