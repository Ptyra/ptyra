import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { test } from "node:test";
import WebSocket from "ws";

test("terminal requires the private key and the launcher's origin", async (t) => {
  const server = spawn(process.execPath, ["browser.mjs"], { cwd: import.meta.dirname });
  t.after(() => server.kill());
  const [line] = await once(server.stdout, "data");
  const url = new URL(line.toString().trim().split(" ").at(-1));
  for (const [origin, key] of [
    ["https://example.org", url.hash.slice(1)],
    [url.origin, "wrong"],
    [url.origin, undefined],
  ]) {
    const socket = new WebSocket("ws://" + url.host + "/terminal", key, { origin });
    await assert.rejects(once(socket, "open"), { code: "ECONNRESET" });
  }
});
