import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync } from "node:fs";

const root = new URL("../", import.meta.url);
const sources = readdirSync(new URL("src/", root)).map((name) => ({
  name,
  text: readFileSync(new URL(`src/${name}`, root), "utf8"),
}));

test("the sources and the examples compile with the libraries ES2022 and WebWorker only", () => {
  const config = JSON.parse(readFileSync(new URL("tsconfig.json", root), "utf8"));
  assert.deepEqual(config.compilerOptions.lib, ["ES2022", "WebWorker"]);
  assert.deepEqual(config.compilerOptions.types, []);
  assert.deepEqual(config.include, ["src", "examples"]);
  const tsc = new URL("node_modules/typescript/bin/tsc", root).pathname;
  execFileSync(process.execPath, [tsc, "--noEmit", "-p", new URL("tsconfig.json", root).pathname], {
    stdio: "inherit",
  });
});

test("the sources import only each other and the noble packages, and log nothing", () => {
  assert.ok(sources.length > 0);
  for (const { name, text } of sources) {
    for (const [, specifier] of text.matchAll(/(?:from|import)\s*\(?\s*"([^"]+)"/g)) {
      assert.match(specifier!, /^(\.\/[a-z]+\.ts|@noble\/(curves|hashes|ciphers)\/[a-z0-9]+\.js)$/, `${name}: ${specifier}`);
    }
    assert.doesNotMatch(text, /\bconsole\b/, name);
  }
});
