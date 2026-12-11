import { test } from "node:test";
import assert from "node:assert/strict";
import net from "node:net";

import { EndpointError, LoopbackRelay } from "../src/index.ts";

function connect(port: number): Promise<void> {
  return new Promise((resolve, reject) => {
    const s = net.connect(port, "127.0.0.1", () => {
      s.destroy();
      resolve();
    });
    s.once("error", reject);
  });
}

test("listens on 127.0.0.1 until closed", async () => {
  const relay = await LoopbackRelay.start(0);
  const url = relay.url();
  assert.match(url, /^ws:\/\/127\.0\.0\.1:[0-9]+$/);
  const port = Number(new URL(url).port);
  await connect(port);
  await relay.close();
  await relay.close();
  assert.equal(relay.url(), url);
  await assert.rejects(connect(port), /ECONNREFUSED/);
});

test("a taken port gives an EndpointError", async (t) => {
  const relay = await LoopbackRelay.start(0);
  t.after(() => relay.close());
  const port = Number(new URL(relay.url()).port);
  await assert.rejects(
    LoopbackRelay.start(port),
    (e) => e instanceof EndpointError && e.kind === "IO" && e.message.includes(String(port)),
  );
});

test("an invalid port is refused", async () => {
  await assert.rejects(LoopbackRelay.start(-1), RangeError);
  await assert.rejects(LoopbackRelay.start(65536), RangeError);
  await assert.rejects(LoopbackRelay.start(1.5), RangeError);
});
