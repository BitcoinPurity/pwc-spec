import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

function read(path: string): string {
  return readFileSync(new URL(path, import.meta.url), "utf8");
}

test("the package depends on the runtime and leaves the player to the app", () => {
  const p = JSON.parse(read("../package.json"));
  assert.equal(p.name, "@bitcoinpurity/pwc-provider-rn");
  assert.deepEqual(p.dependencies, { "@ubjs/core": "0.31.0-8" });
  assert.deepEqual(p.peerDependencies, { "@ubjs/react-native": "0.31.0-8" });
});

test("the entry loads the player before the interface", () => {
  const entry = read("../src/index.ts");
  const player = entry.indexOf('import "@ubjs/react-native";');
  const api = entry.indexOf('export * from "./api";');
  assert.ok(player >= 0, "the player is imported");
  assert.ok(api > player, "the interface is exported after the player");
});
