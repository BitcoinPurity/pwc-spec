// A loopback relay for the tests: the example program of the binding crate, which `npm run generate` builds.
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";

import type { T } from "./harness.ts";

const PROGRAM = fileURLToPath(new URL("../rust/target/debug/examples/loopback_relay", import.meta.url));

/** Starts a relay on a free port; returns its `ws:` URL. */
export async function relay(t: T): Promise<string> {
  const child = spawn(PROGRAM, [], { stdio: ["pipe", "pipe", "inherit"] });
  const exited = new Promise((resolve) => child.once("exit", resolve));
  // The relay serves until its standard input ends.
  t.after(async () => {
    child.stdin.end();
    await exited;
  });
  return new Promise((resolve, reject) => {
    let out = "";
    child.stdout.on("data", (d) => {
      out += d;
      const url = /^(ws:\/\/\S+)\n/.exec(out)?.[1];
      if (url) {
        resolve(url);
      }
    });
    child.once("error", reject);
    void exited.then((code) => reject(new Error(`the loopback relay exited with ${code}`)));
  });
}
