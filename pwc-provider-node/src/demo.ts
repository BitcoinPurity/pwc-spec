#!/usr/bin/env node
// Demo PWC Provider backed by the in-memory wallet, on LOCAL and, with --relay or the loopback relay, on REMOTE.
//
// Usage: pwc-provider-node-demo [--dir DIR] [--approve ask|auto] [--approve-delay-ms N] [--relay URL]...
// [--loopback-relay | --loopback-relay-port N] [--delegation]; --dir is for macOS and Linux, Windows endpoints
// being named pipes. A line on standard input that starts with pwc-remote:// is the pairing URI of a REMOTE Client.
// --loopback-relay runs a relay on 127.0.0.1, port 27180 or that of --loopback-relay-port, for REMOTE Clients on
// this computer such as a browser extension, and pairs through it too. --delegation lets Clients pair as
// delegators, which act on behalf of websites.
import { constants } from "node:os";
import { createInterface } from "node:readline";

import {
  defaultConfig,
  LocalServer,
  LoopbackRelay,
  MemoryBackend,
  MessageSignPrompt,
  PairingPrompt,
  PermissionPrompt,
  Provider,
  PsbtSignPrompt,
  RemotePairingPrompt,
  RemoteServer,
  type GrantChoice,
  type PermissionRequest,
  type Prompt,
  type PromptHandler,
} from "./index.ts";

/** The default port of loopback relays (PWC-REGISTRY-001). */
const LOOPBACK_RELAY_PORT = 27180;

function usage(): never {
  console.error(
    "usage: pwc-provider [--dir DIR] [--approve ask|auto] [--approve-delay-ms N] [--relay URL]..." +
      " [--loopback-relay | --loopback-relay-port N] [--delegation]",
  );
  process.exit(2);
}

function fail(e: unknown): never {
  console.error(`pwc-provider: ${e instanceof Error ? e.message : String(e)}`);
  process.exit(1);
}

/**
 * Grants what was requested: the requested network or regtest, and the requested wallets and accounts or every
 * wallet of that network.
 */
function asRequested(backend: MemoryBackend, r: PermissionRequest): GrantChoice {
  const network = r.network ?? "regtest";
  let walletIds = r.walletIds;
  if (walletIds.length === 0 && r.accountIds.length === 0) {
    walletIds = backend
      .wallets()
      .filter((w) => w.network === network)
      .map((w) => w.walletId);
  }
  return { network, scopes: r.scopes, walletIds, accountIds: r.accountIds, expiresAt: r.expiresAt, constraints: r.constraints };
}

function answer(backend: MemoryBackend, prompt: Prompt, yes: boolean): void {
  if (!yes) {
    prompt.reject();
  } else if (prompt instanceof PermissionPrompt) {
    prompt.grant(asRequested(backend, prompt.request()));
  } else if (
    prompt instanceof PairingPrompt ||
    prompt instanceof RemotePairingPrompt ||
    prompt instanceof PsbtSignPrompt ||
    prompt instanceof MessageSignPrompt
  ) {
    prompt.approve();
  }
}

/** The lines of standard input that answer prompts; null once it has ended. */
class Answers {
  readonly #lines: string[] = [];
  readonly #waiters: ((line: string | null) => void)[] = [];
  #ended = false;

  add(line: string): void {
    const waiter = this.#waiters.shift();
    if (waiter) {
      waiter(line);
    } else {
      this.#lines.push(line);
    }
  }

  end(): void {
    this.#ended = true;
    for (const waiter of this.#waiters.splice(0)) {
      waiter(null);
    }
  }

  take(): Promise<string | null> {
    if (this.#lines.length > 0) {
      return Promise.resolve(this.#lines.shift()!);
    }
    if (this.#ended) {
      return Promise.resolve(null);
    }
    return new Promise((resolve) => this.#waiters.push(resolve));
  }
}

function approveAutomatically(backend: MemoryBackend, delayMs: number): PromptHandler {
  return (prompt) => {
    console.error(`[auto-approve]\n${prompt}`);
    setTimeout(() => answer(backend, prompt, true), delayMs);
  };
}

/** Asks on standard error, one prompt at a time; once standard input has ended, every prompt is refused. */
function ask(backend: MemoryBackend, answers: Answers): PromptHandler {
  let previous = Promise.resolve();
  return (prompt) => {
    previous = previous.then(async () => {
      console.error(`\n${prompt}\nApprove? [y/N] `);
      const line = await answers.take();
      answer(backend, prompt, line?.toLowerCase() === "y");
    });
    return previous;
  };
}

/** Reads standard input: a pairing URI starts a REMOTE pairing, any other line answers a prompt. */
function readInput(remote: RemoteServer | null, answers: Answers): void {
  const input = createInterface({ input: process.stdin });
  input.on("line", (read) => {
    const line = read.trim();
    if (!line.startsWith("pwc-remote://")) {
      answers.add(line);
    } else if (remote === null) {
      console.error("pwc-provider: pass --relay URL or --loopback-relay to pair with a REMOTE Client");
    } else {
      remote.pair(line).then(
        (c) => console.error(`pwc-provider: paired with "${c.claimedName}" as ${c.clientId}`),
        (e: Error) => console.error(`pwc-provider: ${e.message}`),
      );
    }
  });
  input.on("close", () => answers.end());
}

async function main(args: string[]): Promise<void> {
  let dir: string | null = null;
  const relays: string[] = [];
  let auto = false;
  let delayMs = 300;
  let loopbackPort: number | null = null;
  let delegation = false;
  for (let i = 0; i < args.length; i++) {
    const option = args[i];
    if (option === "--loopback-relay") {
      loopbackPort = LOOPBACK_RELAY_PORT;
      continue;
    }
    if (option === "--delegation") {
      delegation = true;
      continue;
    }
    const value = args[++i];
    if (value === undefined) {
      usage();
    }
    switch (option) {
      case "--dir":
        dir = value;
        break;
      case "--relay":
        relays.push(value);
        break;
      case "--approve":
        if (value !== "ask" && value !== "auto") {
          usage();
        }
        auto = value === "auto";
        break;
      case "--approve-delay-ms":
        if (!/^[0-9]+$/.test(value)) {
          usage();
        }
        delayMs = Number(value);
        break;
      case "--loopback-relay-port":
        loopbackPort = Number(value);
        if (!/^[0-9]+$/.test(value) || loopbackPort > 65535) {
          usage();
        }
        break;
      default:
        usage();
    }
  }
  const backend = MemoryBackend.demo();
  const answers = new Answers();
  const prompts = auto ? approveAutomatically(backend, delayMs) : ask(backend, answers);
  const provider = Provider.create(backend, { ...defaultConfig(), delegation }, prompts);
  let server: LocalServer;
  try {
    server = LocalServer.start(provider, dir === null ? {} : { directory: dir });
  } catch (e) {
    fail(e);
  }
  console.error(`pwc-provider listening on ${server.path()}`);
  let loopback: LoopbackRelay | null = null;
  if (loopbackPort !== null) {
    try {
      loopback = await LoopbackRelay.start(loopbackPort);
    } catch (e) {
      fail(e);
    }
    console.error(`pwc-provider runs a loopback relay at ${loopback.url()}`);
    relays.push(loopback.url());
  }
  let remote: RemoteServer | null = null;
  if (relays.length > 0) {
    try {
      remote = RemoteServer.start(provider, relays);
    } catch (e) {
      fail(e);
    }
    console.error(`pwc-provider pairs through ${relays.join(", ")}`);
  }
  readInput(remote, answers);
  if (auto) {
    console.error("WARNING: --approve auto approves every pairing and request without asking. Test use only.");
  }
  for (const signal of ["SIGINT", "SIGTERM"] as const) {
    process.once(signal, async () => {
      await server.close();
      await loopback?.close();
      process.exit(128 + constants.signals[signal]);
    });
  }
}

await main(process.argv.slice(2));
