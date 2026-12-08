// Relay URLs (REMOTE §5.2) and the pairing URI (§4.1).
import { ClientError } from "./errors.ts";

const MAX_RELAYS = 8;
const RELAY_URL = /^(wss|ws):\/\/(\[[0-9a-f:.]+\]|[a-z0-9.-]+)(?::(\d{1,5}))?(?:[/?][^\s#]*)?$/i;

function loopback(host: string): boolean {
  const octets = host.split(".");
  return (
    host === "localhost" ||
    host === "[::1]" ||
    (octets.length === 4 && octets[0] === "127" && octets.every((o) => /^\d{1,3}$/.test(o) && Number(o) <= 255))
  );
}

function usable(url: unknown): url is string {
  const m = typeof url === "string" ? RELAY_URL.exec(url) : null;
  if (!m || Number(m[3] ?? 0) > 65535) {
    return false;
  }
  return m[1]!.toLowerCase() === "wss" || loopback(m[2]!.toLowerCase());
}

/** 1 to 8 different relay URLs: `wss:`, or `ws:` to a loopback host. */
export function relayList(relays: unknown): string[] {
  if (!Array.isArray(relays)) {
    throw new ClientError("invalid_relay", "relays must be a list of URLs");
  }
  const list: string[] = [];
  for (const r of relays) {
    if (!usable(r)) {
      throw new ClientError("invalid_relay", `${JSON.stringify(r)} is not a wss: URL or a ws: URL of a loopback relay`);
    }
    if (!list.includes(r)) {
      list.push(r);
    }
  }
  if (list.length === 0 || list.length > MAX_RELAYS) {
    throw new ClientError("invalid_relay", `${list.length} relays; 1 to ${MAX_RELAYS} are accepted`);
  }
  return list;
}

const encoder = new TextEncoder();

// Every byte but letters and digits, as pwc-client does.
function encode(s: string): string {
  return Array.from(encoder.encode(s), (b) => {
    const c = String.fromCharCode(b);
    return /[A-Za-z0-9]/.test(c) ? c : "%" + b.toString(16).toUpperCase().padStart(2, "0");
  }).join("");
}

export function pairingUri(key: string, secret: string, relays: string[], name: string, delegator: boolean): string {
  const relayParams = relays.map((r) => `&relay=${encode(r)}`).join("");
  return `pwc-remote://${key}?v=1&secret=${secret}${relayParams}&name=${encode(name)}${delegator ? "&delegator=1" : ""}`;
}
