import { test } from "node:test";
import assert from "node:assert/strict";

import { defaultConfig, MessageSignPrompt, PsbtSignPrompt } from "../src/index.ts";
import { ForwardingBackend } from "./forwarding-backend.ts";
import { Harness } from "./harness.ts";

const WPKH = "a-regtest-wpkh";
const SCOPES = [
  "balances:read",
  "utxos:read",
  "transactions:read",
  "psbt:create",
  "psbt:sign",
  "transactions:broadcast",
  "messages:sign",
];
const BACKENDS = ["memory", "javascript", "asynchronous javascript"] as const;

function start(t: { after: (f: () => Promise<void>) => void }, backend: (typeof BACKENDS)[number]) {
  let js: ForwardingBackend | undefined;
  const h = Harness.start(defaultConfig(), (m) =>
    backend === "memory" ? m : (js = new ForwardingBackend(m, backend !== "javascript")),
  );
  t.after(() => h.close());
  return { h, js };
}

for (const backend of BACKENDS) {
  test(`an approved payment is finalized and broadcast (${backend} backend)`, async (t) => {
    const { h, js } = start(t, backend);
    const c = (await h.client(...SCOPES)).client;
    const to = h.memory.receiveAddress("a-regtest-watch").address;
    const created = (
      await c.ok("psbt.create", {
        account_id: WPKH,
        outputs: [{ address: to, amount_sats: "300000" }],
        fee_policy: { type: "wallet_estimate", target_blocks: 6 },
        idempotency_key: "c",
      })
    ).result;
    const op = await c.ok("psbt.sign", { account_id: WPKH, psbt: created.psbt, idempotency_key: "s" });
    assert.equal(op.state, "awaiting_approval");
    const prompt = await h.nextPrompt(PsbtSignPrompt);
    const r = prompt.request();
    assert.equal(r.accountId, WPKH);
    assert.equal(r.network, "regtest");
    assert.deepEqual(r.inputsToSign, [0]);
    assert.equal(r.inputCount, 1);
    assert.equal(r.feeSats, Number(created.fee_sats));
    assert.equal(r.feeRateSatPerKvb, 2000);
    assert.deepEqual(Buffer.from(r.psbt), Buffer.from(created.psbt, "base64"));
    const payment = r.outputs.find((o) => !o.toThisAccount);
    assert.ok(payment);
    assert.equal(payment.address, to);
    assert.equal(payment.amountSats, 300_000);
    assert.ok(payment.scriptPubKey.startsWith("0014"));
    assert.ok(
      r.outputs.some((o) => o.toThisAccount),
      "change",
    );
    assert.ok(String(prompt).includes(`pay 300000 sat to ${to}`), String(prompt));
    prompt.approve();
    const done = await c.waitFor(op.operation_id);
    assert.equal(done.state, "completed", JSON.stringify(done));
    assert.equal(done.result.signing_status, "complete");
    const fin = await c.ok("psbt.finalize", { psbt: done.result.psbt });
    assert.equal(fin.complete, true);
    const sent = await c.ok("transaction.broadcast", {
      account_id: WPKH,
      raw_transaction: fin.raw_transaction,
      idempotency_key: "b",
    });
    assert.equal(sent.state, "completed", JSON.stringify(sent));
    assert.equal(sent.result.txid, fin.txid);
    assert.equal((await c.ok("transaction.get", { account_id: WPKH, txid: fin.txid })).transaction.status, "unconfirmed");

    const address = (await c.ok("utxo.list", { account_id: WPKH })).utxos[0].address;
    const message = "Zahlung an Café – 支付 ✓  \n\t ";
    const sign = await c.ok("message.sign", {
      account_id: WPKH,
      address,
      message,
      format: "bip322-simple",
      idempotency_key: "m",
    });
    const mp = await h.nextPrompt(MessageSignPrompt);
    assert.deepEqual(mp.request(), {
      requester: mp.request().requester,
      accountId: WPKH,
      network: "regtest",
      address,
      message,
      format: "bip322-simple",
    });
    mp.approve();
    const signed = await c.waitFor(sign.operation_id);
    const valid = await c.ok("message.verify", {
      network: "regtest",
      address,
      message,
      signature: signed.result.signature,
      format: "bip322-simple",
    });
    assert.equal(valid.valid, true);
    if (js) {
      for (const m of ["feeEstimate", "createPsbt", "ownsScript", "isUnspent", "ownedOutput", "signPsbt", "broadcast", "signMessage"]) {
        assert.ok(js.called.has(m), `${m} of ${[...js.called]}`);
      }
    }
  });

  test(`rejected signatures (${backend} backend)`, async (t) => {
    const { h } = start(t, backend);
    const c = (await h.client(...SCOPES)).client;
    const to = h.memory.receiveAddress("a-regtest-watch").address;
    const created = (
      await c.ok("psbt.create", {
        account_id: WPKH,
        outputs: [{ address: to, amount_sats: "1000" }],
        fee_policy: { type: "rate", sat_per_kvb: "1000" },
        idempotency_key: "c",
      })
    ).result;
    const op = await c.ok("psbt.sign", { account_id: WPKH, psbt: created.psbt, idempotency_key: "s" });
    (await h.nextPrompt(PsbtSignPrompt)).reject();
    assert.equal((await c.waitFor(op.operation_id)).state, "rejected");
    const address = (await c.ok("utxo.list", { account_id: WPKH })).utxos[0].address;
    const sign = await c.ok("message.sign", {
      account_id: WPKH,
      address,
      message: "m",
      format: "bip322-simple",
      idempotency_key: "m",
    });
    const mp = await h.nextPrompt(MessageSignPrompt);
    assert.equal(mp.isWithdrawn(), false);
    mp.reject();
    assert.equal((await c.waitFor(sign.operation_id)).state, "rejected");
  });
}
