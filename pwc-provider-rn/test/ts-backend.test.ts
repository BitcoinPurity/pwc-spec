import { test } from "node:test";
import assert from "node:assert/strict";

import { PwcError, type WalletInfo } from "../src/api.ts";
import { connected, fails, settled, type Call } from "./client.ts";
import { ForwardingBackend } from "./forwarding-backend.ts";
import { waitFor, type Prompts, type T } from "./harness.ts";

const WPKH = "a-regtest-wpkh";
const SCOPES = [
  "wallets:read",
  "balances:read",
  "addresses:read",
  "addresses:create",
  "transactions:read",
  "utxos:read",
  "psbt:create",
  "psbt:sign",
  "transactions:broadcast",
  "messages:sign",
  "events:read",
];
const METHODS = [
  "wallets",
  "account",
  "balance",
  "receiveAddress",
  "createAddress",
  "addresses",
  "utxos",
  "transactions",
  "ownsScript",
  "isUnspent",
  "feeEstimate",
  "createPsbt",
  "ownedOutput",
  "signPsbt",
  "signMessage",
  "broadcast",
];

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
async function readEverything(call: Call): Promise<unknown[]> {
  const out = [
    await call("wallet.list", {}),
    await call("account.list", { wallet_id: "w-regtest-main" }),
    await call("account.getBalance", { account_id: WPKH }),
    await call("address.getReceiveAddress", { account_id: WPKH }),
    await call("address.create", { account_id: WPKH, label: "Invoice 7", idempotency_key: "a-1" }),
    await call("address.list", { account_id: WPKH }),
  ];
  const utxos = await call("utxo.list", { account_id: WPKH });
  out.push(utxos, await call("transaction.list", { account_id: WPKH }));
  out.push(await call("transaction.get", { account_id: WPKH, txid: utxos.utxos[0].txid }));
  return out.map(dropTimes);
}

/** A payment created, signed, finalized and broadcast, and a signed message. */
async function payAndSign(call: Call, prompts: Prompts, to: string): Promise<void> {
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
  const sign = await call("psbt.sign", { account_id: WPKH, psbt: created.psbt, idempotency_key: "s" });
  (await prompts.next("psbtSign")).approve();
  const signed = await settled(call, sign);
  assert.equal(signed.state, "completed", JSON.stringify(signed));
  const fin = await call("psbt.finalize", { psbt: signed.result.psbt });
  const sent = await settled(
    call,
    await call("transaction.broadcast", { account_id: WPKH, raw_transaction: fin.raw_transaction, idempotency_key: "b" }),
  );
  assert.equal(sent.state, "completed", JSON.stringify(sent));
  assert.equal(sent.result.txid, fin.txid);

  const address = (await call("utxo.list", { account_id: WPKH })).utxos[0].address;
  const message = await call("message.sign", {
    account_id: WPKH,
    address,
    message: "hello",
    format: "bip322-simple",
    idempotency_key: "m",
  });
  (await prompts.next("messageSign")).approve();
  assert.equal((await settled(call, message)).state, "completed");
}

async function forwarding(t: T & { mock: { method: Function } }, async: boolean) {
  let js: ForwardingBackend | undefined;
  const h = await connected(t, SCOPES, { backend: (m) => (js = new ForwardingBackend(m, async)) });
  const printed: unknown[] = [];
  t.mock.method(console, "error", (...args: unknown[]) => printed.push(...args));
  return { ...h, js: js!, printed };
}

for (const async of [false, true]) {
  const kind = async ? "asynchronous" : "synchronous";

  test(`a ${kind} backend serves every method as the in-memory backend does`, async (t) => {
    const direct = await connected(t, SCOPES);
    const expected = await readEverything(direct.call);
    const { call, prompts, memory, js } = await forwarding(t, async);
    assert.deepEqual(await readEverything(call), expected);
    await payAndSign(call, prompts, memory.receiveAddress("a-regtest-watch").address);
    assert.deepEqual(
      METHODS.filter((m) => !js.called.has(m)),
      [],
    );
  });

  test(`a PwcError of a ${kind} backend is the request's error`, async (t) => {
    const { call, js } = await forwarding(t, async);
    js.failures.set("balance", new PwcError("SYNC_INCOMPLETE", "Still syncing", { progress: 0.5 }, true));
    await assert.rejects(call("account.getBalance", { account_id: WPKH }), (e: any) => {
      assert.deepEqual([e.code, e.message, e.details, e.retryable], ["SYNC_INCOMPLETE", "Still syncing", { progress: 0.5 }, true]);
      return true;
    });
    js.failures.set("balance", new PwcError("WALLET_LOCKED", "Locked"));
    await assert.rejects(call("account.getBalance", { account_id: WPKH }), (e: any) => {
      assert.deepEqual([e.code, e.message, e.details, e.retryable], ["WALLET_LOCKED", "Locked", undefined, undefined]);
      return true;
    });
  });

  test(`another exception of a ${kind} backend gives INTERNAL_ERROR and is printed`, async (t) => {
    const { call, js, printed } = await forwarding(t, async);
    const bug = new Error("backend bug");
    js.failures.set("utxos", bug);
    assert.equal(await fails(call, "utxo.list", { account_id: WPKH }), "INTERNAL_ERROR");
    assert.ok(printed.includes(bug), String(printed));
    js.failures.clear();
    await call("utxo.list", { account_id: WPKH });
  });
}

test("a method that cannot fail answers nothing when it throws", async (t) => {
  const { call, js, printed } = await forwarding(t, false);
  js.failures.set("wallets", new Error("backend bug"));
  assert.deepEqual((await call("wallet.list", {})).wallets, []);
  assert.equal(printed.length > 0, true);
});

test("an invalid value gives INTERNAL_ERROR and is printed", async (t) => {
  const { call, js, memory, printed } = await forwarding(t, false);
  js.balance = () => ({ ...memory.balance(WPKH, []), sync: { state: "lost" as never } });
  assert.equal(await fails(call, "account.getBalance", { account_id: WPKH }), "INTERNAL_ERROR");
  assert.ok(printed.some((e) => String(e).includes("balance") && String(e).includes("lost")), String(printed));
  js.receiveAddress = () => ({ ...memory.receiveAddress(WPKH), address: "" });
  assert.equal(await fails(call, "address.getReceiveAddress", { account_id: WPKH }), "INTERNAL_ERROR");
  js.failures.set("balance", new PwcError("NO_SUCH_CODE" as never, "?"));
  assert.equal(await fails(call, "account.getBalance", { account_id: WPKH }), "INTERNAL_ERROR");
});

test("wallet is optional, and used when present", async (t) => {
  const { call, js } = await forwarding(t, false);
  await call("account.getBalance", { account_id: WPKH });
  const asked: string[] = [];
  Object.assign(js, {
    wallet: (id: string): WalletInfo | undefined => {
      asked.push(id);
      return undefined;
    },
  });
  // The account's wallet is looked up after the account; without it, the account is not found.
  assert.equal(await fails(call, "account.getBalance", { account_id: WPKH }), "ACCOUNT_NOT_FOUND");
  assert.ok(asked.includes("w-regtest-main"), String(asked));
});

test("notify from inside a backend method", async (t) => {
  const { call, js, pairing, provider: p } = await forwarding(t, false);
  const events: any[] = [];
  pairing.onEvent((e) => events.push(e));
  js.onBalance = () => p.notify({ type: "account.balanceChanged", accountId: WPKH });
  await call("account.getBalance", { account_id: WPKH });
  await waitFor(() => events.some((e) => e.event_type === "account.balanceChanged"), "the event");
});
