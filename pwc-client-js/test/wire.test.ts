import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

import { encrypt, newSecretKey, signEvent, toBase64, type NostrEvent } from "../src/crypto.ts";
import { Inbox, KIND, split, TransportKey } from "../src/wire.ts";

const utf8 = (s: string) => new TextEncoder().encode(s);
const json = (v: unknown) => utf8(JSON.stringify(v));
const misc = JSON.parse(readFileSync(new URL("../../pwc-testkit/vectors/misc.json", import.meta.url), "utf8"));

test("the split vectors of pwc-testkit; parts of at most 6000 bytes", () => {
  assert.ok(misc.remote_split.vectors.length > 0);
  for (const v of misc.remote_split.vectors) {
    const message = new Uint8Array(v.message_bytes).fill(0x61);
    const parts = split(message);
    assert.equal(parts.length, v.parts, v.id);
    if (v.parts === 1) {
      assert.deepEqual(parts[0], message);
      continue;
    }
    const decoded = parts.map((p) => JSON.parse(new TextDecoder().decode(p)).pwc_part);
    assert.ok(decoded.every((p, i) => p.index === i && p.count === v.parts && p.message_id === decoded[0].message_id));
    assert.match(decoded[0].message_id, /^[0-9a-f]{32}$/);
    assert.ok(decoded.every((p) => Buffer.from(p.data, "base64").length <= 6000));
  }
});

test("parts put together in any order, and authenticated events", () => {
  const client = new TransportKey(newSecretKey());
  const provider = new TransportKey(newSecretKey());
  const value = { jsonrpc: "2.0", id: "1", result: "界".repeat(6666) };
  const parts = split(json(value));
  assert.equal(parts.length, 4);
  const inbox = new Inbox(client);
  const events = parts.map((p) => provider.seal(client.publicKey, p)).reverse();
  assert.equal(inbox.accept(events[0], undefined), undefined);
  assert.ok(inbox.held > 0);
  assert.equal(inbox.accept(events[1], provider.publicKey), undefined);
  assert.equal(inbox.accept(events[2], provider.publicKey), undefined);
  assert.deepEqual(inbox.accept(events[3], provider.publicKey), value);
  assert.equal(inbox.held, 0);
});

test("a message above 16777216 bytes is refused", () => {
  const sender = "ab".repeat(32);
  const inbox = new Inbox(new TransportKey(newSecretKey()));
  const count = Math.ceil(16777216 / 6000);
  assert.ok(count * 6000 > 16777216);
  const slice = toBase64(new Uint8Array(6000).fill(0x20));
  let result: unknown;
  for (let index = 0; index < count; index++) {
    result = inbox.receive(sender, json({ pwc_part: { message_id: "00".repeat(16), index, count, data: slice } }));
  }
  assert.equal(result, undefined);
  assert.equal(inbox.held, 0);
});

test("parts with another count are dropped, and parts expire after 120 seconds", () => {
  const sender = "ab".repeat(32);
  const inbox = new Inbox(new TransportKey(newSecretKey()));
  const part = (index: number, count: number) =>
    json({ pwc_part: { message_id: "00".repeat(16), index, count, data: toBase64(utf8("1")) } });
  const now = Date.now();
  inbox.receive(sender, part(0, 2), now);
  inbox.receive(sender, part(1, 3), now);
  assert.equal(inbox.held, 1);
  inbox.receive(sender, part(0, 2), now);
  assert.equal(inbox.held, 1);
  assert.equal(inbox.receive(sender, part(1, 2), now + 120_000), undefined);
  assert.equal(inbox.held, 1);
  for (const bad of [
    { pwc_part: { message_id: "00".repeat(16), index: 2, count: 2, data: "MQ==" } },
    { pwc_part: { message_id: "00".repeat(16), index: 0, count: 1, data: "MQ==" } },
    { pwc_part: { message_id: "XY".repeat(16), index: 0, count: 2, data: "MQ==" } },
    { pwc_part: { message_id: "00".repeat(16), index: 0, count: 2, data: "" } },
    { pwc_part: { message_id: "00".repeat(16), index: 0, count: 2, data: "MQ==", extra: 1 } },
    { pwc_part: { message_id: "11".repeat(16), index: 0, count: 2, data: "MQ==" }, extra: 1 },
  ]) {
    assert.equal(inbox.receive(sender, json(bad), now + 120_000), undefined);
    assert.equal(inbox.held, 1, JSON.stringify(bad));
  }
});

test("events that fail a check of REMOTE §5.4 or §5.5 are dropped", () => {
  const client = new TransportKey(newSecretKey());
  const provider = new TransportKey(newSecretKey());
  const other = new TransportKey(newSecretKey());
  const message = { jsonrpc: "2.0", method: "pwc.event", params: {} };
  const now = Date.now();
  const at = Math.floor(now / 1000);
  const event = (
    from: TransportKey,
    { kind = KIND, tags = [["p", client.publicKey]], created = at, content = encrypt(json(message), from.conversation(client.publicKey)) } = {},
  ) => signEvent(from.secretKey, kind, tags, content, created);
  const dropped: [string, unknown][] = [
    ["from another key", event(other)],
    ["to another key", event(provider, { tags: [["p", other.publicKey]] })],
    ["with other tags", event(provider, { tags: [["p", client.publicKey], ["e", "00".repeat(32)]] })],
    ["of another kind", event(provider, { kind: 1 })],
    ["301 seconds old", event(provider, { created: at - 301 })],
    ["301 seconds ahead", event(provider, { created: at + 301 })],
    ["that fails decryption", event(provider, { content: encrypt(json(message), other.conversation(client.publicKey)) })],
    ["above 8192 bytes whole", event(provider, { content: encrypt(json({ ...message, x: "x".repeat(8192) }), provider.conversation(client.publicKey)) })],
    ["that is not an event", "EVENT"],
  ];
  const valid = event(provider);
  const { sig, id } = valid;
  dropped.push(["with a wrong id", { ...valid, id: id.replace(/^./, id[0] === "0" ? "1" : "0") }]);
  dropped.push(["with a wrong sig", { ...valid, sig: sig.replace(/^./, sig[0] === "0" ? "1" : "0") }]);
  const inbox = new Inbox(client);
  for (const [why, e] of dropped) {
    assert.equal(inbox.accept(e, provider.publicKey, now), undefined, why);
  }
  assert.deepEqual(inbox.accept(valid, provider.publicKey, now), message);
  assert.equal(inbox.accept(valid, provider.publicKey, now + 299_000), undefined, "seen in the last 600 seconds");
  const restored = new Inbox(client, inbox.seen(now + 299_000));
  assert.equal(restored.accept(valid, provider.publicKey, now + 299_000), undefined, "seen before a restart");
  assert.deepEqual(inbox.seen(now + 600_000), []);
});

test("an event sealed for a peer carries the profile's kind and one p tag", () => {
  const client = new TransportKey(newSecretKey());
  const provider = new TransportKey(newSecretKey());
  const e: NostrEvent = client.seal(provider.publicKey, utf8("{}"));
  assert.equal(e.kind, 27180);
  assert.deepEqual(e.tags, [["p", provider.publicKey]]);
  assert.deepEqual(new Inbox(provider).accept(e, client.publicKey), {});
});
