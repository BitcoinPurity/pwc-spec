// The Rust demo binary with its loopback relay, for the tests that run against it. Build it first: `cargo build --bin pwc-provider` in pwc-provider/.
import { type TestContext } from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const BIN = fileURLToPath(new URL("../../pwc-provider/target/debug/pwc-provider", import.meta.url));
const TERMINAL = ["completed", "failed", "cancelled", "expired"];

export async function waitFor(condition: () => boolean, what: string, ms = 30_000) {
  const end = Date.now() + ms;
  while (!condition()) {
    if (Date.now() > end) {
      throw new Error(`waited in vain for ${what}`);
    }
    await new Promise((resolve) => setTimeout(resolve, 20));
  }
}

export async function demo(t: TestContext) {
  assert.ok(existsSync(BIN), `${BIN} is missing: run cargo build --bin pwc-provider in pwc-provider/`);
  const dir = mkdtempSync(join(tmpdir(), "pwc-e2e-"));
  const child = spawn(BIN, ["--dir", dir, "--approve", "auto", "--delegation", "--loopback-relay-port", "0"], {
    stdio: ["pipe", "ignore", "pipe"],
  });
  let log = "";
  child.stderr.on("data", (d) => (log += d));
  t.after(async () => {
    // The demo reads standard input until it ends, also after SIGTERM.
    const exited = new Promise((resolve) => child.once("exit", resolve));
    child.stdin.end();
    child.kill();
    await exited;
    rmSync(dir, { recursive: true, force: true });
  });
  await waitFor(() => /loopback relay at ws:\/\/\S+/.test(log), "the loopback relay");
  return {
    relay: log.match(/loopback relay at (ws:\/\/\S+)/)![1]!,
    log: () => log,
    pair: (uri: string) => child.stdin.write(`${uri}\n`),
  };
}

export type Call = (method: string, params: Record<string, unknown>) => Promise<any>;

/** Requests permissions and waits for the demo's approval. */
export async function grant(call: Call, params: Record<string, unknown>) {
  let op = await call("session.requestPermissions", params);
  while (!TERMINAL.includes(op.state)) {
    await new Promise((resolve) => setTimeout(resolve, 50));
    op = await call("operation.get", { operation_id: op.operation_id });
  }
  return op;
}
