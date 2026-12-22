import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { test } from "node:test";
import WebSocket from "ws";

async function launch(t, args = [], env = process.env) {
  const bin = process.env.PTYRA_BROWSER_BIN ?? new URL("../extensions/browser/target/debug/ptyra-browser", import.meta.url);
  const server = spawn(bin.pathname ?? bin, args, {
    cwd: import.meta.dirname,
    stdio: ["ignore", "pipe", "inherit"],
    env: { ...env, PTYRA_BROWSER_UI: new URL("./dist", import.meta.url).pathname },
  });
  t.after(() => server.kill());
  // A server that exits first never prints its link. Fail then, do not wait for it.
  const [line] = await Promise.race([
    once(server.stdout, "data"),
    once(server, "exit").then(([code]) => assert.fail(`ptyra-browser exited with ${code} before it printed a link`)),
  ]);
  return new URL(line.toString().trim().split(" ").at(-1));
}

async function verify(url) {
  const secret = url.hash.slice(1);
  assert.match(secret, /^[a-f0-9]{64}$/);
  for (const [origin, key, host] of [
    ["https://example.org", secret, url.host],
    [url.origin, "wrong", url.host],
    [url.origin, undefined, url.host],
    [url.origin, secret, "example.org"],
  ]) {
    const socket = new WebSocket("ws://" + url.host + "/terminal", key, { origin, headers: { host } });
    await assert.rejects(once(socket, "open"), { code: "ECONNRESET" });
  }
}

test("loopback and missing Tailscale use separate private keys", async t => {
  const local = await launch(t);
  const fallback = await launch(t, ["--tailnet"], { ...process.env, PATH: "" });
  assert.equal(local.hostname, "127.0.0.1");
  assert.equal(fallback.hostname, local.hostname);
  assert.notEqual(local.hash, fallback.hash);
  await verify(local);
});

test("tailnet requires the key, host and origin", async t => {
  const ip = spawnSync("tailscale", ["ip", "-4"], { encoding: "utf8", timeout: 3000 });
  if (ip.status !== 0) return t.skip("Tailscale offline");
  const url = await launch(t, ["--tailnet"]);
  assert.equal(url.hostname, ip.stdout.trim());
  await verify(url);
});
