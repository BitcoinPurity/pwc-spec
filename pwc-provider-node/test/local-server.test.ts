import { test } from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { once } from "node:events";
import { chmodSync, existsSync, mkdirSync, rmSync, statSync } from "node:fs";
import net from "node:net";
import { homedir } from "node:os";
import { join } from "node:path";

import { defaultConfig, EndpointError, LocalServer, MemoryBackend, Provider } from "../src/index.ts";
import { tempDir, WINDOWS } from "./harness.ts";
import { LocalClient } from "./local-client.ts";

const unix = { skip: WINDOWS && "Unix endpoints" };

function rejecting(t: { after: (f: () => void) => void }): Provider {
  const memory = MemoryBackend.demo();
  const provider = Provider.create(memory, defaultConfig(), (p) => p.reject());
  t.after(() => {
    provider.close();
    memory.close();
  });
  return provider;
}

function temp(t: { after: (f: () => void) => void }): string {
  const dir = tempDir();
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}

function connectOnce(path: string): Promise<void> {
  return new Promise((resolve, reject) => {
    const s = net.connect(path, () => {
      s.destroy();
      resolve();
    });
    s.once("error", reject);
  });
}

function mode(path: string): number {
  return statSync(path).mode & 0o777;
}

test("endpoint directory and socket permissions", unix, async (t) => {
  const provider = rejecting(t);
  const run = join(temp(t), "run");
  const server = LocalServer.start(provider, { directory: run });
  assert.equal(server.path(), join(run, "pwc-provider.sock"));
  assert.equal(mode(run), 0o700);
  assert.equal(mode(server.path()), 0o600);
  await server.close();
  assert.ok(!existsSync(join(run, "pwc-provider.sock")), "socket removed by close");
  await server.close();
});

test("endpoint errors", unix, async (t) => {
  const tmp = temp(t);
  const open = join(tmp, "open");
  mkdirSync(open);
  chmodSync(open, 0o755);
  const provider = rejecting(t);
  assert.throws(
    () => LocalServer.start(provider, { directory: open }),
    (e) => e instanceof EndpointError && e.kind === "UNSAFE_DIRECTORY" && e.path === open,
  );
  assert.throws(
    () => LocalServer.start(provider, { directory: join(tmp, "d".repeat(120)) }),
    (e) => e instanceof EndpointError && e.kind === "PATH_TOO_LONG",
  );
  const first = LocalServer.start(provider, { directory: join(tmp, "run"), providerId: "other-id" });
  try {
    assert.throws(
      () => LocalServer.start(provider, { directory: join(tmp, "run"), providerId: "other-id" }),
      (e) =>
        e instanceof EndpointError &&
        e.kind === "ALREADY_RUNNING" &&
        e.path === first.path() &&
        e.message.includes("another Provider instance"),
    );
    await connectOnce(first.path());
  } finally {
    await first.close();
  }
});

test("a stale socket is replaced", unix, async (t) => {
  const dir = join(temp(t), "run");
  mkdirSync(dir, { mode: 0o700 });
  const socket = join(dir, "pwc-provider.sock");
  // A process that dies while it listens leaves its socket file; Node.js removes it on a clean close.
  const listen = `require("node:net").createServer().listen(${JSON.stringify(socket)}, () => console.log("ready"))`;
  const child = spawn(process.execPath, ["-e", listen], { stdio: ["ignore", "pipe", "inherit"] });
  await once(child.stdout, "data");
  child.kill("SIGKILL");
  await once(child, "exit");
  assert.ok(existsSync(socket));
  const server = LocalServer.start(rejecting(t), { directory: dir });
  t.after(() => server.close());
  await connectOnce(server.path());
});

test("the default directory is under the user's directories", unix, () => {
  const dir = LocalServer.defaultDirectory();
  assert.ok(dir);
  if (process.platform === "darwin") {
    assert.equal(dir, join(homedir(), "Library", "Application Support", "PWC", "run"));
  } else {
    const runtime = process.env.XDG_RUNTIME_DIR;
    assert.ok(
      (runtime && dir.startsWith(runtime) && dir.endsWith("pwc")) || dir === join(homedir(), ".pwc", "run"),
      dir,
    );
  }
  assert.equal(LocalServer.PROVIDER_ID, "pwc-provider");
});

test("the default endpoint of the platform", async (t) => {
  // Short: the macOS default directory is long and socket paths are limited to 104 bytes there.
  const id = `t-${randomUUID().slice(0, 12)}`;
  const server = LocalServer.start(rejecting(t), { providerId: id });
  t.after(() => server.close());
  if (WINDOWS) {
    assert.ok(server.path().startsWith("\\\\.\\pipe\\pwc-S-1-"), server.path());
    assert.ok(server.path().endsWith(`-${id}`), server.path());
  } else {
    assert.equal(server.path(), join(LocalServer.defaultDirectory()!, `${id}.sock`));
  }
  const client = await LocalClient.connect(server.path());
  t.after(() => client.close());
  assert.equal((await client.hello()).provider_id, id);
});

test("Windows endpoints", { skip: !WINDOWS && "Windows only" }, async (t) => {
  assert.equal(LocalServer.defaultDirectory(), null);
  const id = `pwc-test-${randomUUID()}`;
  const provider = rejecting(t);
  const server = LocalServer.start(provider, { providerId: id });
  t.after(() => server.close());
  assert.throws(
    () => LocalServer.start(provider, { providerId: id }),
    (e) => e instanceof EndpointError && e.kind === "ALREADY_RUNNING" && e.path === server.path(),
  );
  assert.throws(() => LocalServer.start(provider, { directory: temp(t), providerId: id }), /named pipes/);
});

test("a closed Provider cannot be served", () => {
  const memory = MemoryBackend.demo();
  const provider = Provider.create(memory, defaultConfig(), (p) => p.reject());
  provider.close();
  provider.close();
  assert.throws(() => LocalServer.start(provider), /closed/);
  memory.close();
});
