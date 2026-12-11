import { test } from "node:test";
import assert from "node:assert/strict";

import { MemoryBackend, PwcError, type TransactionRecord } from "../src/index.ts";

const WPKH = "a-regtest-wpkh";
const PKH = "a-regtest-pkh";

function demo(t: { after: (f: () => void) => void }): MemoryBackend {
  const m = MemoryBackend.demo();
  t.after(() => m.close());
  return m;
}

/** The unsigned transaction of a version 0 PSBT: the value of its first global key-value pair. */
export function unsignedTx(psbt: Uint8Array): Uint8Array {
  let i = 5;
  const keyLength = psbt[i++]!;
  i += keyLength;
  const first = psbt[i++]!;
  const length = first < 0xfd ? first : first === 0xfd ? psbt[i++]! | (psbt[i++]! << 8) : -1;
  return psbt.slice(i, i + length);
}

function record(m: MemoryBackend, txid: string): TransactionRecord {
  const r = m.transactions(WPKH).find((t) => t.txid === txid);
  assert.ok(r, txid);
  return r;
}

function pwcCode(code: string) {
  return (e: unknown) => e instanceof PwcError && e.code === code;
}

test("inventory", (t) => {
  const m = demo(t);
  assert.equal(m.wallets().length, 6);
  assert.deepEqual(m.wallet("w-regtest-main"), {
    walletId: "w-regtest-main",
    displayName: "Main wallet",
    network: "regtest",
    kind: "software",
    state: "ready",
    accountIds: [WPKH, PKH],
  });
  assert.equal(m.wallet("w-regtest-watch")?.kind, "watch_only");
  assert.equal(m.wallet("no-such-wallet"), null);
  const a = m.account(WPKH);
  assert.ok(a);
  assert.equal(a.walletId, "w-regtest-main");
  assert.equal(a.displayName, "Savings");
  assert.equal(a.canSign, true);
  assert.equal(a.scriptType, "p2wpkh");
  assert.ok(a.methods.includes("psbt.sign"));
  assert.ok(!m.account("a-regtest-watch")?.methods.includes("psbt.sign"));
  assert.equal(m.account(PKH)?.scriptType, "p2pkh");
  assert.equal(m.account("no-such-account"), null);
});

test("balances, addresses, UTXOs and transactions", (t) => {
  const m = demo(t);
  const b = m.balance(WPKH, []);
  assert.equal(b.accountId, WPKH);
  assert.equal(b.network, "regtest");
  assert.deepEqual(b.components, {
    confirmedSats: 1_500_000,
    pendingSelfSats: 0,
    pendingExternalSats: 0,
    pendingOutgoingSats: 0,
    unconfirmedDeltaSats: 0,
    spendableSats: 1_500_000,
    lockedSats: 0,
    immatureSats: 0,
  });
  assert.deepEqual(b.sync, { state: "synced", tipHeight: 1000 });
  assert.ok(b.updatedAt instanceof Date);

  const receive = m.receiveAddress(WPKH);
  assert.equal(receive.role, "receive");
  assert.match(receive.address, /^bcrt1q/);
  const created = m.createAddress(WPKH, "Invoice 7");
  assert.equal(created.label, "Invoice 7");
  assert.equal(created.state, "unused");
  assert.ok(m.addresses(WPKH).some((a) => a.address === created.address && a.label === "Invoice 7"));
  assert.equal(m.createAddress(WPKH, null).label, null);

  const utxos = m.utxos(WPKH, []);
  assert.equal(utxos.length, 2);
  const u = utxos.find((x) => x.valueSats === 1_000_000);
  assert.ok(u);
  assert.equal(u.confirmations, 6);
  assert.equal(u.blockHeight, 995);
  assert.equal(u.spendable, true);
  assert.deepEqual(u.restrictions, []);
  assert.equal(u.isChange, false);
  assert.ok(u.scriptPubKey instanceof Uint8Array);
  assert.equal(m.ownsScript(WPKH, u.scriptPubKey), true);
  assert.equal(m.ownsScript(PKH, u.scriptPubKey), false);
  const outpoint = { txid: u.txid, vout: u.vout };
  assert.equal(m.isUnspent(WPKH, outpoint), true);
  const owned = m.ownedOutput(WPKH, outpoint);
  assert.ok(owned);
  assert.equal(owned.valueSats, 1_000_000);
  assert.deepEqual(owned.scriptPubKey, u.scriptPubKey);
  assert.equal(m.ownedOutput(PKH, outpoint), null);
  const reserved = m.utxos(WPKH, [outpoint]).find((x) => x.txid === u.txid && x.vout === u.vout);
  assert.deepEqual(reserved?.restrictions, ["locked"]);
  assert.equal(m.balance(WPKH, [outpoint]).components.lockedSats, 1_000_000);

  const txs = m.transactions(WPKH);
  assert.equal(txs.length, 2);
  const tx = record(m, u.txid);
  assert.equal(tx.status, "confirmed");
  assert.equal(tx.netChangeSats, 1_000_000);
  assert.equal(tx.replacedByTxid, null);
  assert.equal(m.feeEstimate("regtest", 6), 2000);
});

test("simulation controls", (t) => {
  const m = demo(t);
  const pending = m.receive(WPKH, 40_000, 0);
  assert.equal(m.balance(WPKH, []).components.pendingExternalSats, 40_000);
  assert.equal(record(m, pending).status, "unconfirmed");
  const conflicting = m.receiveConflicting(WPKH, pending, 30_000);
  m.replace("regtest", pending, conflicting);
  const replaced = record(m, pending);
  assert.equal(replaced.status, "replaced");
  assert.equal(replaced.replacedByTxid, conflicting);
  m.dropPending("regtest", conflicting);
  assert.equal(record(m, conflicting).status, "dropped");
  const next = m.receive(WPKH, 25_000, 0);
  m.mine("regtest", 2);
  assert.equal(m.tip("regtest"), 1002);
  assert.equal(record(m, next).confirmations, 2);
  m.reorg("regtest", 2);
  assert.equal(m.tip("regtest"), 1000);
  assert.equal(record(m, next).status, "unconfirmed");
  m.receiveCoinbase(PKH, 5_000_000, 10);
  assert.equal(m.balance(PKH, []).components.immatureSats, 5_000_000);
  const u = m.utxos(WPKH, [])[0]!;
  const outpoint = { txid: u.txid, vout: u.vout };
  m.spendByUser(WPKH, outpoint, u.valueSats - 1000);
  assert.equal(m.isUnspent(WPKH, outpoint), false);
  m.setWalletState("w-regtest-main", "locked");
  assert.equal(m.wallet("w-regtest-main")?.state, "locked");
  m.setOffline("regtest", true);
  assert.equal(m.balance(WPKH, []).sync.state, "offline");
  m.setFeeEstimate("regtest", null);
  assert.equal(m.feeEstimate("regtest", 6), null);
  const w = m.addWallet("w-extra", "Extra", "regtest", "hardware");
  const a = m.addAccount(w, "a-extra", "Extra account", "p2wpkh", false);
  assert.deepEqual(m.wallet(w)?.accountIds, [a]);
  assert.equal(m.account(a)?.canSign, false);
});

test("PSBTs, messages and broadcast", (t) => {
  const m = demo(t);
  const pay = { valueSats: 100_000, scriptPubKey: m.utxos(PKH, [])[0]!.scriptPubKey };
  const created = m.createPsbt(WPKH, { outputs: [pay], feeRate: 2000, selected: null, replaceable: true }, []);
  assert.ok(created.fee > 0 && created.vsize > 0);
  assert.equal(created.inputs.length, 1);
  assert.equal(created.changeOutputIndexes.length, 1);
  const signed = m.signPsbt(WPKH, created.psbt, [0]);
  assert.deepEqual(signed.signedInputs, [0]);
  assert.notEqual(signed.psbt.length, created.psbt.length);
  assert.throws(
    () => m.createPsbt(WPKH, { outputs: [pay], feeRate: 10, selected: null, replaceable: true }, []),
    pwcCode("POLICY_VIOLATION"),
  );
  const script = m.utxos(WPKH, [])[0]!.scriptPubKey;
  assert.ok(m.signMessage(WPKH, script, "hello", "bip322-simple").length > 64);
  assert.throws(() => m.signMessage(WPKH, script, "hello", "bip322-full"), pwcCode("UNSUPPORTED_OPERATION"));
  const unsigned = unsignedTx(created.psbt);
  assert.throws(() => m.broadcast("regtest", unsigned), pwcCode("TRANSACTION_REJECTED"));
  m.setOffline("regtest", true);
  assert.throws(() => m.broadcast("regtest", unsigned), pwcCode("NETWORK_UNAVAILABLE"));
});

test("invalid arguments are refused", (t) => {
  const m = demo(t);
  assert.throws(() => m.receive(WPKH, -1, 0), TypeError);
  assert.throws(() => m.receive(WPKH, 1.5, 0), TypeError);
  assert.throws(() => m.receive("not an id!", 1000, 0), TypeError);
  assert.throws(() => m.addWallet("w-x", "X", "regtest", "paper" as never), TypeError);
  assert.throws(() => m.signPsbt(WPKH, Uint8Array.of(1, 2, 3), [0]), TypeError);
});

test("a closed backend refuses calls", () => {
  const m = MemoryBackend.demo();
  m.close();
  m.close();
  assert.throws(() => m.wallets(), /closed/);
});
