// A Provider on the in-memory backend, and the prompts it delivers.
import { MemoryBackend, Provider, type ConfigOptions, type Prompt, type WalletBackend } from "../src/api.ts";

export type T = { after(f: () => unknown): void };

type Kind = Prompt["kind"];

/** The prompts of a Provider, in the order of delivery. */
export class Prompts {
  readonly delivered: Prompt[] = [];
  private readonly waiting: Prompt[] = [];
  private wake: (() => void) | undefined;

  readonly push = (p: Prompt): void => {
    this.delivered.push(p);
    this.waiting.push(p);
    this.wake?.();
  };

  /** The next prompt, which must be of `kind`. */
  async next<K extends Kind>(kind: K, ms = 10_000): Promise<Extract<Prompt, { kind: K }>> {
    const end = Date.now() + ms;
    while (this.waiting.length === 0) {
      if (Date.now() > end) {
        throw new Error(`no ${kind} prompt`);
      }
      await new Promise<void>((resolve) => {
        this.wake = resolve;
        setTimeout(resolve, 50);
      });
    }
    const p = this.waiting.shift()!;
    if (p.kind !== kind) {
      throw new Error(`a ${p.kind} prompt instead of ${kind}: ${p}`);
    }
    return p as Extract<Prompt, { kind: K }>;
  }
}

export type ProviderOptions = {
  config?: ConfigOptions;
  state?: string;
  /** The backend over the in-memory one; the in-memory one itself by default. */
  backend?: (memory: MemoryBackend) => WalletBackend;
};

export function provider(t: T, options: ProviderOptions = {}) {
  const memory = MemoryBackend.demo();
  const prompts = new Prompts();
  const p = Provider.create({
    backend: options.backend?.(memory) ?? memory,
    onPrompt: prompts.push,
    config: options.config,
    state: options.state,
  });
  t.after(() => {
    p.close();
    memory.close();
  });
  return { memory, prompts, provider: p };
}

export async function waitFor(condition: () => boolean, what: string, ms = 10_000): Promise<void> {
  const end = Date.now() + ms;
  while (!condition()) {
    if (Date.now() > end) {
      throw new Error(`waited in vain for ${what}`);
    }
    await new Promise((resolve) => setTimeout(resolve, 20));
  }
}
