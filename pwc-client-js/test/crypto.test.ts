import { test } from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";

import {
  conversationKey,
  decrypt,
  encrypt,
  fromHex,
  messageKeys,
  newSecretKey,
  paddedLength,
  publicKey,
  sas,
  signEvent,
  toHex,
  verifyEvent,
} from "../src/crypto.ts";

const NIP44_SOURCE = "https://raw.githubusercontent.com/paulmillr/nip44/main/nip44.vectors.json";
const NIP44_SHA256 = "269ed0f69e4c192512cc779e78c555090cebc7c785b609e338a62afc3ce25040";

const vectorFile = (name: string) => readFileSync(new URL(name, import.meta.url));
const sha256 = (data: Uint8Array | string) => createHash("sha256").update(data).digest("hex");
const utf8 = (s: string) => new TextEncoder().encode(s);

const nip44Bytes = vectorFile("vectors/nip44.vectors.json");
const nip44 = JSON.parse(nip44Bytes.toString()).v2;

test(`the NIP-44 vectors are those of ${NIP44_SOURCE}`, () => {
  assert.equal(sha256(nip44Bytes), NIP44_SHA256);
});

test("R-03: the SAS vectors of pwc-testkit", () => {
  const misc = JSON.parse(vectorFile("../../pwc-testkit/vectors/misc.json").toString());
  assert.ok(misc.remote_sas.vectors.length > 0);
  for (const v of misc.remote_sas.vectors) {
    assert.equal(sas(fromHex(v.client_key), fromHex(v.provider_key), fromHex(v.secret)), v.sas, v.id);
  }
});

test("NIP-44 conversation keys", () => {
  for (const v of nip44.valid.get_conversation_key) {
    assert.equal(toHex(conversationKey(fromHex(v.sec1), v.pub2)), v.conversation_key);
  }
  for (const v of nip44.invalid.get_conversation_key) {
    assert.throws(() => conversationKey(fromHex(v.sec1), v.pub2), Error, v.note);
  }
});

test("NIP-44 message keys and padding", () => {
  const key = fromHex(nip44.valid.get_message_keys.conversation_key);
  for (const v of nip44.valid.get_message_keys.keys) {
    const k = messageKeys(key, fromHex(v.nonce));
    assert.deepEqual(
      [toHex(k.chachaKey), toHex(k.chachaNonce), toHex(k.hmacKey)],
      [v.chacha_key, v.chacha_nonce, v.hmac_key],
    );
  }
  for (const [length, padded] of nip44.valid.calc_padded_len) {
    assert.equal(paddedLength(length), padded);
  }
});

test("NIP-44 encryption and decryption", () => {
  for (const v of nip44.valid.encrypt_decrypt) {
    const key = conversationKey(fromHex(v.sec1), publicKey(fromHex(v.sec2)));
    assert.equal(toHex(key), v.conversation_key);
    assert.equal(encrypt(utf8(v.plaintext), key, fromHex(v.nonce)), v.payload);
    assert.equal(new TextDecoder().decode(decrypt(v.payload, key)), v.plaintext);
  }
  for (const v of nip44.valid.encrypt_decrypt_long_msg) {
    const plaintext = v.pattern.repeat(v.repeat);
    assert.equal(sha256(plaintext), v.plaintext_sha256);
    const payload = encrypt(utf8(plaintext), fromHex(v.conversation_key), fromHex(v.nonce));
    assert.equal(sha256(payload), v.payload_sha256);
    assert.equal(new TextDecoder().decode(decrypt(payload, fromHex(v.conversation_key))), plaintext);
  }
  for (const length of nip44.invalid.encrypt_msg_lengths) {
    assert.throws(() => encrypt(new Uint8Array(length), newSecretKey()));
  }
  for (const v of nip44.invalid.decrypt) {
    assert.throws(() => decrypt(v.payload, fromHex(v.conversation_key)), Error, v.note);
  }
});

test("an event signed here verifies, and fails once changed", () => {
  const secret = newSecretKey();
  const recipient = publicKey(newSecretKey());
  const event = signEvent(secret, 27180, [["p", recipient]], "content");
  assert.equal(event.pubkey, publicKey(secret));
  assert.ok(Math.abs(event.created_at - Date.now() / 1000) < 5);
  assert.ok(verifyEvent(event));
  assert.equal(verifyEvent({ ...event, content: "other" }), false);
  assert.equal(verifyEvent({ ...event, created_at: event.created_at + 1 }), false);
  const sig = event.sig.slice(0, -1) + (event.sig.endsWith("0") ? "1" : "0");
  assert.equal(verifyEvent({ ...event, sig }), false);
  assert.equal(verifyEvent({ ...event, pubkey: recipient }), false);
  assert.equal(verifyEvent({ ...event, sig: "not hex" }), false);
});

test("an event signed by pwc-provider verifies here and decrypts", () => {
  const fixture = JSON.parse(vectorFile("vectors/provider-event.json").toString());
  assert.ok(verifyEvent(fixture.event));
  const key = conversationKey(fromHex(fixture.client_secret_key), fixture.event.pubkey);
  const message = JSON.parse(new TextDecoder().decode(decrypt(fixture.event.content, key)));
  assert.equal(message.method, "remote.paired");
  assert.deepEqual(fixture.event.tags, [["p", publicKey(fromHex(fixture.client_secret_key))]]);
});
