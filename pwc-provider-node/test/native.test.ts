import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { copyFileSync, readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

import { LIBRARY, loadedFrom, platform } from "../src/native.ts";
import { tempDir } from "./harness.ts";
import { ROOT } from "./peer.ts";

/** Where a fresh Node.js process loads the native library from. */
function loadedInFreshProcess(env: NodeJS.ProcessEnv): string {
  const specifier = pathToFileURL(join(ROOT, "src", "native.ts")).href;
  const script = `import(${JSON.stringify(specifier)}).then((m) => console.log(m.loadedFrom))`;
  return execFileSync(process.execPath, ["-e", script], { env, encoding: "utf8" }).trim();
}

test("the platform is one of the four of the package", () => {
  assert.ok(["linux-x86_64", "linux-aarch64", "macos-aarch64", "windows-x86_64"].includes(platform()), platform());
});

test("the library loads from the package by default", () => {
  const env = { ...process.env };
  delete env.PWC_PROVIDER_NODE_LIBRARY;
  assert.equal(loadedInFreshProcess(env), join(ROOT, "natives", platform(), LIBRARY));
  assert.equal(loadedFrom, join(ROOT, "natives", platform(), LIBRARY));
});

test("PWC_PROVIDER_NODE_LIBRARY takes precedence", (t) => {
  const dir = tempDir();
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const copy = join(dir, LIBRARY);
  copyFileSync(join(ROOT, "natives", platform(), LIBRARY), copy);
  assert.equal(loadedInFreshProcess({ ...process.env, PWC_PROVIDER_NODE_LIBRARY: copy }), copy);
});

test("the package depends on no other package", () => {
  const manifest = JSON.parse(readFileSync(join(ROOT, "package.json"), "utf8"));
  assert.equal(manifest.dependencies, undefined);
  assert.deepEqual(manifest.files, ["dist", "natives"]);
});
