// NIP-01 events, BIP-340 signatures, NIP-44 version 2 and the SAS of REMOTE §4.4, from the noble packages.
import { chacha20 } from "@noble/ciphers/chacha.js";
import { equalBytes } from "@noble/ciphers/utils.js";
import { schnorr, secp256k1 } from "@noble/curves/secp256k1.js";
import { expand, extract } from "@noble/hashes/hkdf.js";
import { hmac } from "@noble/hashes/hmac.js";
import { sha256 } from "@noble/hashes/sha2.js";

export type NostrEvent = {
  id: string;
  pubkey: string;
  created_at: number;
  kind: number;
  tags: string[][];
  content: string;
  sig: string;
};

const encoder = new TextEncoder();

export function randomBytes(length: number): Uint8Array {
  return crypto.getRandomValues(new Uint8Array(length));
}

export function toHex(bytes: Uint8Array): string {
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

export function isHex(s: unknown, bytes: number): s is string {
  return typeof s === "string" && s.length === bytes * 2 && /^[0-9a-f]*$/.test(s);
}

export function fromHex(s: string): Uint8Array {
  if (s.length % 2 !== 0 || !/^[0-9a-f]*$/.test(s)) {
    throw new Error("invalid hex");
  }
  return Uint8Array.from({ length: s.length / 2 }, (_, i) => parseInt(s.slice(i * 2, i * 2 + 2), 16));
}

const ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

export function toBase64(bytes: Uint8Array): string {
  let out = "";
  for (let i = 0; i < bytes.length; i += 3) {
    const n = (bytes[i]! << 16) | ((bytes[i + 1] ?? 0) << 8) | (bytes[i + 2] ?? 0);
    out += ALPHABET[n >> 18]! + ALPHABET[(n >> 12) & 63]!;
    out += i + 1 < bytes.length ? ALPHABET[(n >> 6) & 63]! : "=";
    out += i + 2 < bytes.length ? ALPHABET[n & 63]! : "=";
  }
  return out;
}

export function fromBase64(s: string): Uint8Array {
  if (s.length % 4 !== 0 || !/^[A-Za-z0-9+/]*={0,2}$/.test(s)) {
    throw new Error("invalid base64");
  }
  const padding = s.endsWith("==") ? 2 : s.endsWith("=") ? 1 : 0;
  const out = new Uint8Array((s.length / 4) * 3 - padding);
  for (let i = 0, o = 0; i < s.length; i += 4) {
    const n = [0, 1, 2, 3].reduce((acc, j) => (acc << 6) | Math.max(ALPHABET.indexOf(s[i + j]!), 0), 0);
    for (const byte of [n >> 16, (n >> 8) & 255, n & 255]) {
      if (o < out.length) {
        out[o++] = byte;
      }
    }
  }
  return out;
}

export function newSecretKey(): Uint8Array {
  return schnorr.utils.randomSecretKey();
}

/** The x-only public key, 64 lowercase hex characters. */
export function publicKey(secretKey: Uint8Array): string {
  return toHex(schnorr.getPublicKey(secretKey));
}

export function conversationKey(secretKey: Uint8Array, peer: string): Uint8Array {
  if (!isHex(peer, 32)) {
    throw new Error("invalid public key");
  }
  const shared = secp256k1.getSharedSecret(secretKey, fromHex("02" + peer));
  return extract(sha256, shared.subarray(1), encoder.encode("nip44-v2"));
}

export function messageKeys(conversationKey: Uint8Array, nonce: Uint8Array) {
  const keys = expand(sha256, conversationKey, nonce, 76);
  return { chachaKey: keys.subarray(0, 32), chachaNonce: keys.subarray(32, 44), hmacKey: keys.subarray(44, 76) };
}

export function paddedLength(length: number): number {
  if (length <= 32) {
    return 32;
  }
  const next = 1 << (Math.floor(Math.log2(length - 1)) + 1);
  const chunk = next <= 256 ? 32 : next / 8;
  return chunk * (Math.floor((length - 1) / chunk) + 1);
}

export function encrypt(plaintext: Uint8Array, conversationKey: Uint8Array, nonce = randomBytes(32)): string {
  if (plaintext.length < 1 || plaintext.length > 65535) {
    throw new Error("invalid plaintext length");
  }
  const padded = new Uint8Array(2 + paddedLength(plaintext.length));
  padded[0] = plaintext.length >> 8;
  padded[1] = plaintext.length & 255;
  padded.set(plaintext, 2);
  const k = messageKeys(conversationKey, nonce);
  const ciphertext = chacha20(k.chachaKey, k.chachaNonce, padded);
  const mac = hmac(sha256, k.hmacKey, concat(nonce, ciphertext));
  return toBase64(concat(Uint8Array.of(2), nonce, ciphertext, mac));
}

export function decrypt(payload: string, conversationKey: Uint8Array): Uint8Array {
  if (payload.length < 132 || payload.length > 87472) {
    throw new Error("invalid payload size");
  }
  const data = fromBase64(payload);
  if (data.length < 99 || data.length > 65603 || data[0] !== 2) {
    throw new Error("invalid payload");
  }
  const nonce = data.subarray(1, 33);
  const ciphertext = data.subarray(33, data.length - 32);
  const k = messageKeys(conversationKey, nonce);
  if (!equalBytes(hmac(sha256, k.hmacKey, concat(nonce, ciphertext)), data.subarray(data.length - 32))) {
    throw new Error("invalid MAC");
  }
  const padded = chacha20(k.chachaKey, k.chachaNonce, ciphertext);
  const length = (padded[0]! << 8) | padded[1]!;
  if (length === 0 || padded.length !== 2 + paddedLength(length)) {
    throw new Error("invalid padding");
  }
  return padded.slice(2, 2 + length);
}

function eventId(e: Omit<NostrEvent, "id" | "sig">): string {
  return toHex(sha256(encoder.encode(JSON.stringify([0, e.pubkey, e.created_at, e.kind, e.tags, e.content]))));
}

export function signEvent(
  secretKey: Uint8Array,
  kind: number,
  tags: string[][],
  content: string,
  createdAt = Math.floor(Date.now() / 1000),
): NostrEvent {
  const unsigned = { pubkey: publicKey(secretKey), created_at: createdAt, kind, tags, content };
  const id = eventId(unsigned);
  return { id, ...unsigned, sig: toHex(schnorr.sign(fromHex(id), secretKey)) };
}

export function verifyEvent(e: NostrEvent): boolean {
  if (
    !isHex(e.id, 32) ||
    !isHex(e.pubkey, 32) ||
    !isHex(e.sig, 64) ||
    !Number.isSafeInteger(e.created_at) ||
    !Number.isSafeInteger(e.kind) ||
    typeof e.content !== "string" ||
    !Array.isArray(e.tags) ||
    !e.tags.every((t) => Array.isArray(t) && t.every((s) => typeof s === "string")) ||
    eventId(e) !== e.id
  ) {
    return false;
  }
  try {
    return schnorr.verify(fromHex(e.sig), fromHex(e.id), fromHex(e.pubkey));
  } catch {
    return false;
  }
}

/** The six-digit SAS of REMOTE §4.4: Client key, then Provider key, then the secret. */
export function sas(client: Uint8Array, provider: Uint8Array, secret: Uint8Array): string {
  const h = sha256(concat(encoder.encode("PWC-REMOTE-1 sas\0"), client, provider, secret));
  const prefix = ((h[0]! << 24) | (h[1]! << 16) | (h[2]! << 8) | h[3]!) >>> 0;
  return (prefix % 1_000_000).toString().padStart(6, "0");
}

export function concat(...parts: Uint8Array[]): Uint8Array {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let offset = 0;
  for (const p of parts) {
    out.set(p, offset);
    offset += p.length;
  }
  return out;
}
