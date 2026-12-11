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
