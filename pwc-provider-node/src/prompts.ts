// The Provider's requests for a User decision.
import { call } from "./errors.ts";
import type { NativePrompt, PromptReply } from "./native.ts";
import type * as T from "./types.ts";

/**
 * A request for a User decision. A prompt that is never answered is refused when it is garbage-collected. An
 * answer to a withdrawn prompt has no effect; a second answer throws.
 */
export abstract class Prompt {
  readonly #reply: PromptReply;
  readonly #text: string;

  protected constructor(reply: PromptReply, text: string) {
    this.#reply = reply;
    this.#text = text;
  }

  /** Whether the Provider withdrew the prompt: its connection closed, it expired or was canceled. */
  isWithdrawn(): boolean {
    return this.#reply.isWithdrawn();
  }

  /** Refuses the request. */
  reject(): void {
    this.answer(false);
  }

  protected answer(approve: boolean): void {
    if (!this.#reply.answer(approve)) {
      throw new Error("the prompt was already answered");
    }
  }

  protected answerGrant(choice: T.GrantChoice): void {
    if (!call(() => this.#reply.grant(choice))) {
      throw new Error("the prompt was already answered");
    }
  }

  /** The text the Rust library shows for this prompt. */
  toString(): string {
    return this.#text;
  }
}

export class PairingPrompt extends Prompt {
  readonly #request: T.PairingRequest;

  constructor(reply: PromptReply, text: string, request: T.PairingRequest) {
    super(reply, text);
    this.#request = request;
  }

  request(): T.PairingRequest {
    return this.#request;
  }

  approve(): void {
    this.answer(true);
  }
}

export class RemotePairingPrompt extends Prompt {
  readonly #request: T.RemotePairingRequest;
  readonly #delegator: boolean;

  constructor(reply: PromptReply, text: string, request: T.RemotePairingRequest, delegator: boolean) {
    super(reply, text);
    this.#request = request;
    this.#delegator = delegator;
  }

  request(): T.RemotePairingRequest {
    return this.#request;
  }

  /**
   * The Client asks to act on behalf of websites (REMOTE §4.6). The wallet will trust the website identities it
   * reports, and each website still needs its own permission.
   */
  isDelegator(): boolean {
    return this.#delegator;
  }

  approve(): void {
    this.answer(true);
  }
}

export class PermissionPrompt extends Prompt {
  readonly #request: T.PermissionRequest;

  constructor(reply: PromptReply, text: string, request: T.PermissionRequest) {
    super(reply, text);
    this.#request = request;
  }

  request(): T.PermissionRequest {
    return this.#request;
  }

  /** Grants `choice`; an invalid choice throws a `TypeError` and leaves the prompt unanswered. */
  grant(choice: T.GrantChoice): void {
    this.answerGrant(choice);
  }
}

export class PsbtSignPrompt extends Prompt {
  readonly #request: T.PsbtSignRequest;

  constructor(reply: PromptReply, text: string, request: T.PsbtSignRequest) {
    super(reply, text);
    this.#request = request;
  }

  request(): T.PsbtSignRequest {
    return this.#request;
  }

  approve(): void {
    this.answer(true);
  }
}

export class MessageSignPrompt extends Prompt {
  readonly #request: T.MessageSignRequest;

  constructor(reply: PromptReply, text: string, request: T.MessageSignRequest) {
    super(reply, text);
    this.#request = request;
  }

  request(): T.MessageSignRequest {
    return this.#request;
  }

  approve(): void {
    this.answer(true);
  }
}

/**
 * Receives the Provider's requests for a User decision, one at a time, on the main thread; the prompt may be
 * answered later. A handler that throws, or whose Promise rejects, refuses its prompt.
 */
export type PromptHandler = (prompt: Prompt) => T.MaybePromise<void>;

function prompt(p: NativePrompt, reply: PromptReply): Prompt {
  switch (p.kind) {
    case "pairing":
      return new PairingPrompt(reply, p.text, p.pairing!);
    case "remotePairing":
      return new RemotePairingPrompt(reply, p.text, p.remotePairing!, p.delegator);
    case "permissions":
      return new PermissionPrompt(reply, p.text, p.permissions!);
    case "signPsbt":
      return new PsbtSignPrompt(reply, p.text, p.signPsbt!);
    case "signMessage":
      return new MessageSignPrompt(reply, p.text, p.signMessage!);
  }
}

function refuse(p: Prompt, e: unknown): void {
  console.error("pwc-provider: the prompt handler failed:", e);
  try {
    p.reject();
  } catch {
    // Already answered.
  }
}

/** The function the native library calls with each prompt. */
export function promptDispatcher(handler: PromptHandler): (p: NativePrompt, reply: PromptReply) => void {
  return (native, reply) => {
    const p = prompt(native, reply);
    try {
      const r = handler(p);
      if (r instanceof Promise) {
        r.catch((e: unknown) => refuse(p, e));
      }
    } catch (e) {
      refuse(p, e);
    }
  };
}
