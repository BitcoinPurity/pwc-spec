// The relay and the REMOTE Client of the Rust tests (`pwc-provider/examples/remote_peer.rs`) as a process, which
// reports what it sees in JSON lines.
import assert from "node:assert/strict";
import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import { once } from "node:events";
import { dirname, join } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

import { Queue } from "./local-client.ts";

export const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const PROVIDER = join(ROOT, "..", "pwc-provider");
const PROGRAM = join(PROVIDER, "target", "debug", "examples", process.platform === "win32" ? "remote_peer.exe" : "remote_peer");

/** Builds `remote_peer` with the cargo of `$CARGO`, or the one on the path. */
export function buildPeer(): void {
  execFileSync(process.env.CARGO ?? "cargo", ["build", "--locked", "--example", "remote_peer"], {
    cwd: PROVIDER,
    stdio: ["ignore", "inherit", "inherit"],
  });
}

/** The lines of a stream, parsed as JSON. */
export function jsonLines(stream: NodeJS.ReadableStream): Queue<any> {
  const lines = new Queue<any>();
  createInterface({ input: stream }).on("line", (l) => lines.push(JSON.parse(l)));
  return lines;
}

export class Peer {
  readonly #process: ChildProcess;
  readonly #lines: Queue<any>;
  readonly uri: string;
  readonly relay: string;

  private constructor(process: ChildProcess, lines: Queue<any>, first: any) {
    this.#process = process;
    this.#lines = lines;
    this.uri = first.uri;
    this.relay = first.relay;
  }

  static async start(...options: string[]): Promise<Peer> {
    const p = spawn(PROGRAM, options, { stdio: ["ignore", "pipe", "inherit"] });
    const lines = jsonLines(p.stdout!);
    const first = await lines.poll(30_000);
    assert.ok(first, "the peer's URI");
    return new Peer(p, lines, first);
  }

  async next(): Promise<any> {
    const line = await this.#lines.poll(60_000);
    assert.ok(line, "a line of the peer");
    return line;
  }

  async close(): Promise<void> {
    if (this.#process.exitCode === null && this.#process.signalCode === null) {
      const exit = once(this.#process, "exit");
      this.#process.kill();
      await exit;
    }
  }
}
