import { test } from "node:test";
import assert from "node:assert/strict";

import { ClientError } from "../src/errors.ts";
import { pairingUri, relayList } from "../src/uri.ts";

const refused = (relays: unknown) =>
  assert.throws(() => relayList(relays), (e: unknown) => e instanceof ClientError && e.code === "invalid_relay");

test("R-33 (Client side): loopback ws: URLs are accepted, other ws: URLs refused", () => {
  for (const url of ["ws://127.0.0.1:27180", "ws://[::1]:27180", "ws://localhost:4000", "ws://127.4.5.6:1/x"]) {
    assert.deepEqual(relayList([url]), [url]);
  }
  for (const url of ["ws://relay.example.com", "ws://128.0.0.1:1", "ws://[::2]:1", "ws://127.0.0.256:1"]) {
    refused([url]);
  }
});

test("a relay list holds 1 to 8 different wss: URLs", () => {
  assert.deepEqual(relayList(["wss://a.example", "wss://b.example/x", "wss://a.example"]), [
    "wss://a.example",
    "wss://b.example/x",
  ]);
  assert.equal(relayList(Array.from({ length: 8 }, (_, i) => `wss://r${i}.example`)).length, 8);
  refused(Array.from({ length: 9 }, (_, i) => `wss://r${i}.example`));
  refused([]);
  refused("wss://a.example");
  refused([42]);
  for (const url of ["https://a.example", "wss://", "wss://a example", "wss://a.example:65536", "wss://u@a.example"]) {
    refused([url]);
  }
});

test("the pairing URI, with delegator=1 for a delegator", () => {
  const key = "ab".repeat(32);
  const secret = "cd".repeat(16);
  const relays = ["ws://127.0.0.1:27180", "wss://relay.example/a?b=c"];
  const uri = pairingUri(key, secret, relays, "My extension", true);
  assert.ok(uri.startsWith(`pwc-remote://${key}?v=1&secret=${secret}&relay=`));
  assert.ok(uri.endsWith("&delegator=1"));
  assert.doesNotMatch(uri.slice("pwc-remote://".length), /[^A-Za-z0-9%&=?]/);
  const query = new URLSearchParams(uri.split("?").slice(1).join("?"));
  assert.deepEqual(query.getAll("relay"), relays);
  assert.equal(query.get("name"), "My extension");
  assert.equal(query.get("delegator"), "1");
  assert.doesNotMatch(pairingUri(key, secret, relays, "Wallet page", false), /delegator/);
});
