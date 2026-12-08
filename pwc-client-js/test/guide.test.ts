// Runs the example of PWC-CLIENT-GUIDE-001 §5.2 against the Rust demo binary.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

import { connect, documentEnded, forward } from "../examples/guide.ts";
import { resume } from "../src/index.ts";
import { demo, grant } from "./demo.ts";
import { MemoryStorage } from "./scripted.ts";

test("the extension of the Client guide pairs once and forwards the requests of each document", async (t) => {
  const wallet = await demo(t);
  const storage = new MemoryStorage();
  const compared: string[] = [];
  let pairing = await connect(storage, [wallet.relay], {
    showUri: (uri) => wallet.pair(uri),
    compare: async (sas) => {
      compared.push(sas);
      return wallet.log().includes(`authentication code: ${sas}`);
    },
  });
  t.after(() => pairing.close());
  assert.equal(compared.length, 1);
  assert.equal(pairing.delegator, true);
  assert.match(wallet.log(), /The application will act on behalf of websites/);

  const sessions = new Map<string, string>();
  const page = { documentId: "D1", origin: "https://shop.example", private: false };
  const op = await grant((m, p) => forward(pairing, sessions, page, m, p), {
    scopes: ["wallets:read"],
    idempotency_key: "shop-1",
  });
  assert.equal(op.state, "completed");
  assert.match(wallet.log(), /the website "https:\/\/shop\.example" \(reported by the application;/);
  const first = sessions.get(page.documentId);
  assert.deepEqual(
    pairing.delegates.map((d) => d.delegateId),
    [first],
  );

  // The service worker is stopped and started again: the pairing and its sessions come from the storage.
  pairing.close();
  pairing = await connect(storage, [wallet.relay], {
    showUri: () => assert.fail("paired again"),
    compare: () => assert.fail("paired again"),
  });
  const listed: any = await forward(pairing, sessions, page, "wallet.list", {});
  assert.ok(listed.wallets.length > 0);
  assert.equal(sessions.get(page.documentId), first);

  // Another document of the same origin has its own session, with the grants of the origin.
  const tab = { documentId: "D2", origin: "https://shop.example", private: false };
  const fromTab: any = await forward(pairing, sessions, tab, "wallet.list", {});
  assert.ok(fromTab.wallets.length > 0);
  assert.equal(pairing.delegates.length, 2);

  // The wallet no longer knows the first session, as after it was restarted; here another instance closes it.
  const [twin] = (await resume(storage)).pairings;
  await twin!.closeDelegate(first!);
  twin!.close();
  const again: any = await forward(pairing, sessions, page, "wallet.list", {});
  assert.ok(again.wallets.length > 0);
  assert.notEqual(sessions.get(page.documentId), first);
  assert.equal(pairing.delegates.length, 2);

  await documentEnded(pairing, sessions, page.documentId);
  await documentEnded(pairing, sessions, tab.documentId);
  assert.deepEqual(pairing.delegates, []);
  assert.equal(sessions.size, 0);
});

test("PWC-CLIENT-GUIDE-001 §5.2 quotes the example as it is", () => {
  const guide = readFileSync(new URL("../../specs/PWC-Client-Guide-v0.2.0-EN.md", import.meta.url), "utf8");
  const quoted = guide.split("\n### 5.2 ")[1]?.match(/```typescript\n([\s\S]*?)```/)?.[1];
  const example = readFileSync(new URL("../examples/guide.ts", import.meta.url), "utf8");
  assert.equal(quoted, example.slice(example.indexOf("import ")));
});
