// The four prompts of a REMOTE Provider. Each is answered once; one never answered is refused when it is
// garbage-collected.
import { call } from "./errors";
import type { JsPrompt, NativePromptInterface } from "./generated";
import type * as T from "./types";

abstract class BasePrompt {
  private readonly reply: NativePromptInterface;
  private readonly text: string;

  protected constructor(p: JsPrompt) {
    this.reply = p.reply;
    this.text = p.text;
  }

  /** The Provider no longer waits for an answer: the request ended or timed out. Answering it has no effect. */
  isWithdrawn(): boolean {
    return this.reply.isWithdrawn();
  }

  /** The text of the Rust library for this prompt. */
  toString(): string {
    return this.text;
  }

  /** Refuses. */
  reject(): void {
    call(() => this.reply.answer(false));
  }

  protected approveReply(): void {
    call(() => this.reply.answer(true));
  }

  protected grantReply(choice: T.GrantChoice): void {
    call(() => this.reply.grant(choice));
  }
}

/**
 * REMOTE §4.2: a Client asks to pair; its name is a claim. The User compares `sas`, 6 digits, with the code the
 * Client shows. `clientKey` is the Client's transport public key, 64 hex characters. `isDelegator`: the Client asks
 * to act on behalf of websites (REMOTE §4.6).
 */
export class RemotePairingPrompt extends BasePrompt {
  readonly kind = "remotePairing";
  readonly claimedName: string;
  readonly relays: string[];
  readonly sas: string;
  readonly clientKey: string;
  readonly isDelegator: boolean;

  /** @internal */
  constructor(p: JsPrompt) {
    super(p);
    const r = p.remotePairing!;
    this.claimedName = r.claimedName;
    this.relays = r.relays;
    this.sas = r.sas;
    this.clientKey = r.clientKey;
    this.isDelegator = r.isDelegator;
  }

  approve(): void {
    this.approveReply();
  }
}

/** Core §8.1: a permission request; unknown wallet and account identifiers have been removed. */
export class PermissionPrompt extends BasePrompt {
  readonly kind = "permission";
  readonly requester: T.Requester;
  readonly scopes: string[];
  readonly network?: string;
  readonly walletIds: string[];
  readonly accountIds: string[];
  readonly expiresAt?: Date;
  readonly constraints?: T.GrantConstraints;

  /** @internal */
  constructor(p: JsPrompt) {
    super(p);
    const r = p.permission!;
    this.requester = r.requester;
    this.scopes = r.scopes;
    this.network = r.network;
    this.walletIds = r.walletIds;
    this.accountIds = r.accountIds;
    this.expiresAt = r.expiresAt;
    this.constraints = r.constraints;
  }

  /** Grants what the User chose, which the Provider narrows to the request. An invalid choice throws `TypeError`. */
  grant(choice: T.GrantChoice): void {
    this.grantReply(choice);
  }
}

/** A `psbt.sign` request; every field is computed from the PSBT and the wallet, not from the Client. */
export class PsbtSignPrompt extends BasePrompt {
  readonly kind = "psbtSign";
  readonly requester: T.Requester;
  readonly accountId: string;
  readonly network: string;
  readonly inputsToSign: number[];
  readonly inputCount: number;
  readonly outputs: T.OutputSummary[];
  readonly feeSats: number;
  readonly feeRateSatPerKvb: number;
  readonly psbt: Uint8Array;

  /** @internal */
  constructor(p: JsPrompt) {
    super(p);
    const r = p.psbtSign!;
    this.requester = r.requester;
    this.accountId = r.accountId;
    this.network = r.network;
    this.inputsToSign = r.inputsToSign;
    this.inputCount = r.inputCount;
    this.outputs = r.outputs;
    this.feeSats = r.feeSats;
    this.feeRateSatPerKvb = r.feeRateSatPerKvb;
    this.psbt = r.psbt;
  }

  approve(): void {
    this.approveReply();
  }
}

/** A `message.sign` request with the exact message. */
export class MessageSignPrompt extends BasePrompt {
  readonly kind = "messageSign";
  readonly requester: T.Requester;
  readonly accountId: string;
  readonly network: string;
  readonly address: string;
  readonly message: string;
  readonly format: T.MessageFormat;

  /** @internal */
  constructor(p: JsPrompt) {
    super(p);
    const r = p.messageSign!;
    this.requester = r.requester;
    this.accountId = r.accountId;
    this.network = r.network;
    this.address = r.address;
    this.message = r.message;
    this.format = r.format as T.MessageFormat;
  }

  approve(): void {
    this.approveReply();
  }
}

export type Prompt = RemotePairingPrompt | PermissionPrompt | PsbtSignPrompt | MessageSignPrompt;

/** Called on the JavaScript thread for each prompt, one at a time, in order: the next waits for its Promise. */
export type PromptHandler = (prompt: Prompt) => void | Promise<void>;

export function prompt(p: JsPrompt): Prompt {
  switch (p.kind) {
    case "remotePairing":
      return new RemotePairingPrompt(p);
    case "permission":
      return new PermissionPrompt(p);
    case "psbtSign":
      return new PsbtSignPrompt(p);
    default:
      return new MessageSignPrompt(p);
  }
}
