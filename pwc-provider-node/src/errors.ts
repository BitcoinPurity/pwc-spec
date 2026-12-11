// The errors of the SDK, and the conversion of the native library's errors into them.
import type { ErrorCode } from "./types.ts";

/** Core §10 `PwcError`: thrown by the in-memory backend and by JavaScript backends. */
export class PwcError extends Error {
  readonly code: ErrorCode;
  /** A JSON value, or null. */
  readonly details: unknown;
  readonly retryable: boolean | null;

  constructor(code: ErrorCode, message: string, details: unknown = null, retryable: boolean | null = null) {
    super(message);
    this.name = "PwcError";
    this.code = code;
    this.details = details;
    this.retryable = retryable;
  }
}

export type EndpointErrorKind = "UNSAFE_DIRECTORY" | "PATH_TOO_LONG" | "ALREADY_RUNNING" | "NAME_TAKEN" | "IO";

/** The LOCAL endpoint, or the port of a loopback relay, cannot be used. */
export class EndpointError extends Error {
  readonly kind: EndpointErrorKind;
  /** The endpoint's path or directory; empty when there is none. */
  readonly path: string;

  constructor(kind: EndpointErrorKind, message: string, path: string) {
    super(message);
    this.name = "EndpointError";
    this.kind = kind;
    this.path = path;
  }
}

export type RemoteErrorKind =
  | "INVALID_RELAY"
  | "INVALID_URI"
  | "REFUSED"
  | "EXPIRED"
  | "RELAY_UNAVAILABLE"
  | "DELEGATION_DISABLED";

/**
 * A REMOTE server or pairing failed. `INVALID_RELAY`: a relay is not a `wss:` URL or a `ws:` URL on a loopback
 * host, or the list is empty or too long. `INVALID_URI`: the pairing URI is not one of REMOTE §4.1. `REFUSED`: the
 * User refused the pairing. `EXPIRED`: the Client did not answer in time. `RELAY_UNAVAILABLE`: no relay of the
 * Client could be reached. `DELEGATION_DISABLED`: the Client asked to be a delegator and the configuration does not
 * allow delegation.
 */
export class RemoteError extends Error {
  readonly kind: RemoteErrorKind;

  constructor(kind: RemoteErrorKind, message: string) {
    super(message);
    this.name = "RemoteError";
    this.kind = kind;
  }
}

export type StateErrorKind = "CORRUPT" | "UNSUPPORTED_VERSION";

/** A snapshot of `Provider.saveState` cannot be restored. */
export class StateError extends Error {
  readonly kind: StateErrorKind;

  constructor(kind: StateErrorKind, message: string) {
    super(message);
    this.name = "StateError";
    this.kind = kind;
  }
}

const MARKER = "pwc-native:";

/** The status codes of Node-API's argument conversions. */
const CONVERSIONS = new Set([
  "InvalidArg",
  "ObjectExpected",
  "StringExpected",
  "NameExpected",
  "FunctionExpected",
  "NumberExpected",
  "BooleanExpected",
  "ArrayExpected",
  "BigintExpected",
  "DateExpected",
  "ArrayBufferExpected",
]);

/** An error of the native library as the SDK's error; invalid arguments are `TypeError`s. */
export function converted(e: unknown): unknown {
  if (!(e instanceof Error)) {
    return e;
  }
  if (e.message.startsWith(MARKER)) {
    // Node-API may append where the value was, such as " on JsGrantChoice.expiresAt".
    const end = e.message.lastIndexOf("}") + 1;
    const d = JSON.parse(e.message.slice(MARKER.length, end));
    switch (d.type) {
      case "invalid":
        return new TypeError(d.message + e.message.slice(end));
      case "pwc":
        return new PwcError(d.code, d.message, d.details ?? null, d.retryable ?? null);
      case "endpoint":
        return new EndpointError(d.kind, d.message, d.path);
      case "remote":
        return new RemoteError(d.kind, d.message);
      case "state":
        return new StateError(d.kind, d.message);
      default:
        return new Error(d.message);
    }
  }
  if (CONVERSIONS.has((e as { code?: string }).code ?? "")) {
    return new TypeError(e.message);
  }
  return e;
}

/** Runs a call into the native library. */
export function call<T>(f: () => T): T {
  try {
    return f();
  } catch (e) {
    throw converted(e);
  }
}

/** Runs an asynchronous call into the native library. */
export async function settle<T>(f: () => Promise<T>): Promise<T> {
  try {
    return await f();
  } catch (e) {
    throw converted(e);
  }
}
