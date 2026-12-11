// The errors of the package, and the conversion of the binding's NativeError into them.
import { NativeError, NativeError_Tags } from "./generated";
import type { ErrorCode } from "./types";

/** Core §10 `PwcError`: thrown by the in-memory backend and by TypeScript backends. */
export class PwcError extends Error {
  readonly code: ErrorCode;
  /** A JSON value. */
  readonly details?: unknown;
  readonly retryable?: boolean;

  constructor(code: ErrorCode, message: string, details?: unknown, retryable?: boolean) {
    super(message);
    this.name = "PwcError";
    this.code = code;
    this.details = details;
    this.retryable = retryable;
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

/** A state of `Provider.saveState` cannot be restored. */
export class StateError extends Error {
  readonly kind: StateErrorKind;

  constructor(kind: StateErrorKind, message: string) {
    super(message);
    this.name = "StateError";
    this.kind = kind;
  }
}

/** An error of the binding as the package's error; invalid arguments are `TypeError`s. */
export function converted(e: unknown): unknown {
  if (!(e instanceof Error && NativeError.instanceOf(e))) {
    return e;
  }
  switch (e.tag) {
    case NativeError_Tags.Invalid:
      return new TypeError(e.inner.message);
    case NativeError_Tags.Failed:
      return new Error(e.inner.message);
    case NativeError_Tags.Pwc: {
      const d = e.inner;
      const details = d.details === undefined ? undefined : JSON.parse(d.details);
      return new PwcError(d.code as ErrorCode, d.message, details, d.retryable);
    }
    case NativeError_Tags.Remote:
      return new RemoteError(e.inner.kind as RemoteErrorKind, e.inner.message);
    case NativeError_Tags.State:
      return new StateError(e.inner.kind as StateErrorKind, e.inner.message);
  }
}

/** Runs a call into the binding. */
export function call<T>(f: () => T): T {
  try {
    return f();
  } catch (e) {
    throw converted(e);
  }
}

/** Runs an asynchronous call into the binding. */
export async function settle<T>(f: () => Promise<T>): Promise<T> {
  try {
    return await f();
  } catch (e) {
    throw converted(e);
  }
}
