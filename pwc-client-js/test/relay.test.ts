import { test, type TestContext } from "node:test";
import assert from "node:assert/strict";

import { newSecretKey, verifyEvent } from "../src/crypto.ts";
import { RelayConnection } from "../src/relay.ts";
import { TransportKey } from "../src/wire.ts";
import { fakeSockets } from "./fake-socket.ts";

const URL = "wss://relay.example";
const key = new TransportKey(newSecretKey());
const peer = new TransportKey(newSecretKey()).publicKey;
const seal = (n: number) => key.seal(peer, new TextEncoder().encode(`{"n":${n}}`));
const events = (sent: any[]) => sent.filter((m) => m[0] === "EVENT").map((m) => m[1].id);

function clock(t: TestContext) {
  t.mock.timers.enable({ apis: ["setTimeout", "Date"], now: 1_800_000_000_000 });
  return (ms: number) => t.mock.timers.tick(ms);
}

test("reconnection after 1 second, doubling to 60; a connection not open in 10 seconds is given up", (t) => {
  const tick = clock(t);
  const sockets = fakeSockets(t);
  const relay = new RelayConnection(URL, key);
  assert.equal(sockets.length, 1);
  for (const seconds of [1, 2, 4, 8, 16, 32, 60, 60]) {
    sockets.at(-1)!.drop();
    const n = sockets.length;
    tick(seconds * 1000 - 1);
    assert.equal(sockets.length, n, `before ${seconds} s`);
    tick(1);
    assert.equal(sockets.length, n + 1, `after ${seconds} s`);
  }
  sockets.at(-1)!.open();
  sockets.at(-1)!.drop();
  tick(1000);
  assert.equal(sockets.length, 10, "1 second again after a connection was open");
  tick(10_000);
  assert.ok(sockets[9]!.closed);
  tick(1999);
  assert.equal(sockets.length, 10);
  tick(1);
  assert.equal(sockets.length, 11);
  relay.close();
  assert.ok(sockets[10]!.closed);
  tick(120_000);
  assert.equal(sockets.length, 11, "no connection after close");
});

test("NIP-42: the subscription and the refused events are sent again once after authentication", (t) => {
  clock(t);
  const sockets = fakeSockets(t);
  const received: unknown[] = [];
  let ready = 0;
  const relay = new RelayConnection(URL, key, { event: (e) => received.push(e), ready: () => ready++ });
  const s = sockets[0]!;
  s.open();
  const subscription = ["REQ", "pwc", { kinds: [27180], "#p": [key.publicKey] }];
  assert.deepEqual(s.sent, [subscription]);
  s.deliver(["EOSE", "pwc"]);
  assert.equal(ready, 1);
  const e1 = seal(1);
  relay.send(e1, Date.now() + 30_000);
  assert.deepEqual(events(s.sent), [e1.id]);
  s.deliver(["OK", e1.id, false, "auth-required: authenticate first"]);
  s.deliver(["AUTH", "challenge-1"]);
  const [auth, again, resent] = s.sent.slice(2);
  assert.equal(auth[0], "AUTH");
  assert.equal(auth[1].kind, 22242);
  assert.equal(auth[1].pubkey, key.publicKey);
  assert.deepEqual(auth[1].tags, [["relay", URL], ["challenge", "challenge-1"]]);
  assert.ok(verifyEvent(auth[1]));
  assert.deepEqual(again, subscription);
  assert.deepEqual(resent, ["EVENT", e1]);
  s.deliver(["OK", e1.id, false, "auth-required: still"]);
  assert.equal(s.sent.length, 5, "sent again once only");
  s.deliver(["EVENT", "pwc", e1]);
  s.deliver(["EVENT", "other", e1]);
  assert.deepEqual(received, [e1]);
  relay.close();
});

test("one event at a time: the next after the relay's answer, or after 2 seconds", (t) => {
  const tick = clock(t);
  const sockets = fakeSockets(t);
  const relay = new RelayConnection(URL, key);
  const [e1, e2, e3] = [seal(1), seal(2), seal(3)];
  relay.send(e1, Date.now() + 30_000);
  relay.send(e2, Date.now() + 30_000);
  const s = sockets[0]!;
  s.open();
  assert.deepEqual(s.sent, [["EVENT", e1]], "a publishing connection does not subscribe");
  s.deliver(["OK", e1.id, true, ""]);
  assert.deepEqual(events(s.sent), [e1.id, e2.id]);
  relay.send(e3, Date.now() + 30_000);
  tick(1999);
  assert.deepEqual(events(s.sent), [e1.id, e2.id]);
  tick(1);
  assert.deepEqual(events(s.sent), [e1.id, e2.id, e3.id]);
  relay.close();
});

test("a refusal as rate-limited pauses 30 seconds, then 60; an event past its deadline is not sent", (t) => {
  const tick = clock(t);
  const sockets = fakeSockets(t);
  const relay = new RelayConnection(URL, key);
  const s = sockets[0]!;
  s.open();
  const [e1, e2, e3] = [seal(1), seal(2), seal(3)];
  relay.send(e1, Date.now() + 600_000);
  relay.send(e2, Date.now() + 600_000);
  relay.send(e3, Date.now() + 10_000);
  for (const pause of [30_000, 60_000]) {
    const n = s.sent.length;
    s.deliver(["OK", e1.id, false, "rate-limited: slow down"]);
    tick(pause - 1);
    assert.equal(s.sent.length, n, `nothing during ${pause} ms`);
    tick(1);
    assert.deepEqual(s.sent.at(-1), ["EVENT", e1]);
  }
  s.deliver(["OK", e1.id, false, "rate-limited: slow down"]);
  assert.deepEqual(events(s.sent), [e1.id, e1.id, e1.id, e2.id], "sent again twice at most");
  s.deliver(["OK", e2.id, true, ""]);
  assert.deepEqual(events(s.sent), [e1.id, e1.id, e1.id, e2.id]);
  relay.close();
});

test("events wait for a connection, and a lost connection is made again", (t) => {
  const tick = clock(t);
  const sockets = fakeSockets(t);
  const relay = new RelayConnection(URL, key);
  const e1 = seal(1);
  relay.send(e1, Date.now() + 30_000);
  sockets[0]!.drop();
  tick(1000);
  sockets[1]!.open();
  assert.deepEqual(sockets[1]!.sent, [["EVENT", e1]]);
  relay.close();
});
