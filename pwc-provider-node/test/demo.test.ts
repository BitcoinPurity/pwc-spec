// The demo program, run as `node src/demo.ts`; it is given `--dir`, which Windows does not have.
import { before, test } from "node:test";
import assert from "node:assert/strict";
import { spawn, type ChildProcess } from "node:child_process";
import { once } from "node:events";
import { existsSync, readFileSync, rmSync } from "node:fs";
import net from "node:net";
import { join } from "node:path";

import { LoopbackRelay } from "../src/index.ts";
import { tempDir, WINDOWS } from "./harness.ts";
import { sleep } from "./local-client.ts";
import { buildPeer, Peer, ROOT } from "./peer.ts";

const options = { skip: WINDOWS && "the demo is given --dir" };

before(buildPeer);

type T = { after: (f: () => unknown) => void };

function temp(t: T): string {
  const dir = tempDir();
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}

function demo(t: T, args: string[], stderr: "ignore" | "pipe" = "ignore"): ChildProcess {
  const p = spawn(process.execPath, [join(ROOT, "src", "demo.ts"), ...args], {
    stdio: ["pipe", "ignore", stderr],
  });
  t.after(async () => {
    if (p.exitCode === null && p.signalCode === null) {
      const exit = once(p, "exit");
      p.kill();
      await exit;
    }
  });
  return p;
}

/** Everything the process writes to standard error, as it arrives. */
function output(p: ChildProcess): () => string {
  let text = "";
  p.stderr!.setEncoding("utf8");
  p.stderr!.on("data", (chunk: string) => (text += chunk));
  return () => text;
}

async function until(condition: () => boolean, p: ChildProcess, what: () => string): Promise<void> {
  const deadline = Date.now() + 20_000;
  while (!condition()) {
    assert.ok(Date.now() < deadline && p.exitCode === null, what());
    await sleep(20);
  }
}

function freePort(): Promise<number> {
  return new Promise((resolve) => {
    const s = net.createServer().listen(0, "127.0.0.1", () => {
      const port = (s.address() as net.AddressInfo).port;
      s.close(() => resolve(port));
    });
  });
}

test("the LOCAL conformance runner reports no failure", options, async (t) => {
  const tmp = temp(t);
  const run = join(tmp, "run");
  const provider = demo(t, ["--dir", run, "--approve", "auto", "--approve-delay-ms", "300"]);
  const socket = join(run, "pwc-provider.sock");
  await until(() => existsSync(socket), provider, () => "the Provider did not start");
  const report = join(tmp, "report.json");
  const runner = spawn(
    "python3",
    [join(ROOT, "..", "pwc-testkit", "local_runner.py"), "--socket", socket, "--pair", "--allow-destructive", "--report", report],
    { stdio: ["ignore", "pipe", "pipe"] },
  );
  let text = "";
  runner.stdout!.on("data", (chunk) => (text += chunk));
  runner.stderr!.on("data", (chunk) => (text += chunk));
  const [code] = await once(runner, "exit");
  assert.equal(code, 0, text);
  const outcomes: string[] = JSON.parse(readFileSync(report, "utf8")).results.map(
    (r: any) => `${r.id}=${r.outcome}`,
  );
  assert.ok(
    outcomes.every((o) => o.endsWith("=pass") || o.endsWith("=manual")),
    String(outcomes),
  );
  assert.equal(outcomes.filter((o) => o.endsWith("=pass")).length, 16, text);
});

test("the demo pairs from a URI on its standard input", options, async (t) => {
  const peer = await Peer.start();
  t.after(() => peer.close());
  const p = demo(t, ["--dir", join(temp(t), "run"), "--approve", "auto", "--approve-delay-ms", "50", "--relay", peer.relay]);
  p.stdin!.write(`${peer.uri}\n`);
  assert.match((await peer.next()).sas, /^[0-9]{6}$/);
  assert.ok((await peer.next()).session.client_id.startsWith("cl-"));
  assert.equal((await peer.next()).done, true);
});

test("the demo serves a delegator through its loopback relay", options, async (t) => {
  const port = await freePort();
  const p = demo(
    t,
    ["--dir", join(temp(t), "run"), "--approve", "auto", "--approve-delay-ms", "50", "--delegation", "--loopback-relay-port", String(port)],
    "pipe",
  );
  const log = output(p);
  const url = `ws://127.0.0.1:${port}`;
  await until(() => log().includes(`pwc-provider runs a loopback relay at ${url}\n`), p, log);
  const peer = await Peer.start("--delegator", "--relay", url);
  t.after(() => peer.close());
  p.stdin!.write(`${peer.uri}\n`);
  assert.match((await peer.next()).sas, /^[0-9]{6}$/);
  assert.ok((await peer.next()).delegate.client_id.startsWith("cl-"));
  assert.equal((await peer.next()).operation.state, "completed");
  assert.equal((await peer.next()).done, true);
  assert.ok(log().includes("https://shop.example"), log());
});

test("the demo stops when the port of its loopback relay is taken", options, async (t) => {
  const taken = await LoopbackRelay.start(0);
  t.after(() => taken.close());
  const port = new URL(taken.url()).port;
  const p = demo(t, ["--dir", join(temp(t), "run"), "--loopback-relay-port", port], "pipe");
  const log = output(p);
  const [code] = await once(p, "exit");
  assert.equal(code, 1, log());
  assert.ok(log().includes(`cannot start the loopback relay on port ${port}`), log());
});

test("the demo refuses unknown options", async (t) => {
  const p = demo(t, ["--frobnicate"], "pipe");
  const log = output(p);
  const [code] = await once(p, "exit");
  assert.equal(code, 2);
  assert.match(log(), /^usage: pwc-provider /);
});
