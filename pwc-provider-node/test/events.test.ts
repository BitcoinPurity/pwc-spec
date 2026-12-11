import { test } from "node:test";
import assert from "node:assert/strict";

import { Harness } from "./harness.ts";

test("notify delivers events to authorized Clients", async (t) => {
  const h = Harness.start();
  t.after(() => h.close());
  const listener = (await h.client("events:read", "wallets:read", "balances:read", "transactions:read")).client;
  const noEvents = (await h.client("balances:read")).client;

  h.provider.notify({ type: "account.balanceChanged", accountId: "a-regtest-wpkh" });
  let e = await listener.nextEvent();
  assert.equal(e.event_type, "account.balanceChanged");
  assert.equal(e.account_id, "a-regtest-wpkh");
  await noEvents.noEvent();

  const txid = "ab".repeat(32);
  h.provider.notify({ type: "account.transactionChanged", accountId: "a-regtest-wpkh", txid, status: "confirmed" });
  e = await listener.nextEvent();
  assert.equal(e.event_type, "account.transactionChanged");
  assert.equal(e.payload.txid, txid);
  assert.equal(e.payload.status, "confirmed");

  h.provider.notify({ type: "wallet.syncChanged", walletId: "w-regtest-main" });
  e = await listener.nextEvent();
  assert.equal(e.event_type, "wallet.syncChanged");
  assert.equal(e.payload.sync.state, "synced");

  h.memory.setWalletState("w-regtest-main", "locked");
  h.provider.notify({ type: "wallet.locked", walletId: "w-regtest-main" });
  e = await listener.nextEvent();
  assert.equal(e.event_type, "wallet.locked");
  assert.equal(e.payload.wallet_id, "w-regtest-main");
  h.provider.notify({ type: "account.balanceChanged", accountId: "a-regtest-wpkh" });
  await listener.noEvent();

  h.memory.setWalletState("w-regtest-main", "ready");
  h.provider.notify({ type: "wallet.unlocked", walletId: "w-regtest-main" });
  assert.equal((await listener.nextEvent()).event_type, "wallet.unlocked");
  h.provider.notify({ type: "account.balanceChanged", accountId: "a-mainnet-wpkh" });
  await listener.noEvent();
});

test("invalid events are refused", (t) => {
  const h = Harness.start();
  t.after(() => h.close());
  assert.throws(() => h.provider.notify({ type: "wallet.locked", walletId: "not an id!" }), TypeError);
  assert.throws(
    () => h.provider.notify({ type: "account.transactionChanged", accountId: "a", txid: "xyz", status: "confirmed" }),
    TypeError,
  );
  assert.throws(() => h.provider.notify({ type: "wallet.exploded" } as never), TypeError);
});
