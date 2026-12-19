import assert from "node:assert/strict";
import { mkdtempSync, rmSync } from "node:fs";
import test from "node:test";
import activate, { deactivate } from "./main.mjs";

test("activate_registers_handlers_and_posts", { timeout: 3000 }, async (t) => {
  const dir = mkdtempSync("/tmp/po-");
  const env = process.env;
  process.env = { ...env, HOME: dir, XDG_RUNTIME_DIR: dir };
  t.after(() => {
    process.env = env;
    rmSync(dir, { recursive: true, force: true });
  });
  const handlers = new Map();
  const { promise, resolve } = Promise.withResolvers();
  const start = performance.now();
  await activate({
    panels: {
      handle: (name, fn) => handlers.set(name, fn),
      post: (name, state) => resolve({ name, state }),
    },
    log: t.diagnostic.bind(t),
  });
  try {
    assert.deepEqual([...handlers.keys()].sort(), ["answer", "hello", "openApp", "search", "select"]);
    const { name, state } = await promise;
    assert.ok(performance.now() - start < 1000);
    assert.equal(name, "state");
    assert.equal(state.status.server, "down");
    assert.deepEqual(await handlers.get("hello")({}), state);
  } finally {
    const end = performance.now();
    await deactivate();
    assert.ok(performance.now() - end < 2000);
  }
});
