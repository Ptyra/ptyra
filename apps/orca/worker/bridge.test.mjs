import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { channel } from "node:diagnostics_channel";
import { once } from "node:events";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { connect, Socket } from "node:net";
import { createInterface } from "node:readline";
import test from "node:test";
import { setTimeout as sleep } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { createBridge, location } from "./bridge.mjs";

const binary = fileURLToPath(new URL("../../../target/debug/ptyra", import.meta.url));

async function until(check, ms = 3000) {
  const end = performance.now() + ms;
  while (!(await check())) {
    assert.ok(performance.now() < end, `timed out waiting for ${check}`);
    await sleep(10);
  }
}

function fixture(t) {
  const dir = mkdtempSync("/tmp/po-");
  mkdirSync(dir + "/ptyra");
  const loc = location({ XDG_RUNTIME_DIR: dir }, "linux");
  let child, socket, bridge;
  async function stop() {
    socket?.destroy();
    if (child?.exitCode === null && !child.signalCode) {
      child.kill();
      await once(child, "exit");
    }
  }
  t.after(async () => {
    await bridge?.stop();
    await stop();
    rmSync(dir, { recursive: true, force: true });
  });

  async function startServer(account) {
    child = spawn(binary, ["serve"], {
      detached: true, stdio: ["ignore", "ignore", "inherit"],
      env: {
        ...process.env, PTYRA_SOCKET: loc.control, PTYRA_STATE: dir, PTYRA_GRID_DIR: dir,
        PTYRA_ACCOUNT: account, SHELL: "/bin/bash", PTYRA_SKIP_USER_RC: "1",
      },
    });
    await until(() => existsSync(loc.control) && existsSync(dir + "/view.secret"), 10000);
    socket = connect(loc.control);
    const lines = createInterface({ input: socket })[Symbol.asyncIterator]();
    async function exchange(request) {
      socket.write(JSON.stringify(request) + "\n");
      const reply = JSON.parse((await lines.next()).value);
      if (reply.error) throw new Error(reply.error.message);
      return reply.result;
    }
    if (account) await exchange({ account });
    const call = (method, params = {}) => exchange({ jsonrpc: "2.0", id: 1, method, params });
    const [{ id: pane }] = await call("pane.list");
    async function prompt(target) {
      assert.ok((await call("pane.wait_for", { pane: target, until: "prompt", timeout: 5000 })).ready);
    }
    await prompt(pane);
    async function run(command, target = pane) {
      const result = await call("block.run", { pane: target, command, wait: true, timeout: 5000 });
      assert.equal(result.block.exit_code, 0);
      await call("input.release", { pane: target });
      await prompt(target);
    }
    return { dir, stop, call, run, prompt, pane };
  }

  function startBridge(location = loc) {
    const posts = [];
    bridge = createBridge({
      location, log: t.diagnostic.bind(t),
      post(name, state) {
        assert.equal(name, "state");
        posts.push({ time: performance.now(), state });
      },
    });
    bridge.start();
    const last = () => posts.at(-1)?.state;
    const wait = (check, ms) => until(() => last() && check(last()), ms);
    return { ...bridge, posts, last, wait };
  }
  return { dir, loc, startServer, startBridge };
}

test("desktop_locations", () => {
  assert.equal(location({ HOME: "/home/me" }, "darwin").control,
    "/home/me/Library/Application Support/ptyra/ptyra.sock");
  assert.equal(location({}, "linux").control, `/run/user/${process.getuid()}/ptyra/ptyra.sock`);
  assert.equal(location({ XDG_RUNTIME_DIR: "/tmp/user" }, "linux").control,
    "/tmp/user/ptyra/ptyra.sock");
});

test("relays_tree_agents_asks_and_blocks", async (t) => {
  const f = fixture(t);
  const { call, run, pane, prompt } = await f.startServer("tester");
  const b = f.startBridge();
  await run("echo hi");
  const { id } = await call("ask.open", { prompt: "ok?", choices: [{ label: "yes", keys: "y" }] });
  await b.wait(s => s.status.server === "running" && s.asks.length);
  const state = b.last();
  assert.equal(state.tree[0].tabs.length, 1);
  assert.equal(state.tree[0].tabs[0].panes[0].id, pane);
  assert.deepEqual(state.asks, [{ id, pane, prompt: "ok?", choices: ["yes"] }]);
  const selected = await b.handle("select", { pane });
  const block = selected.blocks.find(row => row.command === "echo hi");
  assert.equal(block.exit, 0);
  assert.equal(block.pane, pane);
  assert.deepEqual(await b.handle("search", { pane, query: "hi" }), [block]);
  assert.ok(!JSON.stringify(selected).includes(readFileSync(f.loc.secretPath(), "utf8")));
  const second = (await call("pane.create")).id;
  await prompt(second);
  await assert.rejects(call("occupant.start", { pane: second, name: "agent", command: "sleep 10", timeout: 50 }), /Timeout/);
  await b.wait(s => s.agents.length);
  assert.deepEqual(b.last().agents, [{ pane: second, name: "agent", state: "unknown" }]);
  assert.equal((await b.handle("select", { pane: second })).pane, second);
  await b.wait(s => s.pane === second);
  assert.ok(b.last().blocks.every(row => row.pane === second));
  await assert.rejects(b.handle("select", { pane: "missing" }), /UnknownPane/);
});

test("worker_carries_reported_agent", async (t) => {
  const f = fixture(t);
  const { call, pane, prompt } = await f.startServer();
  const b = f.startBridge();
  await b.wait(s => s.status.server === "running");
  // The agent's report lasts while its command runs; a wrong token changes nothing.
  const report = (token, state) => String.raw`printf '\033]7701;%s;claude;${state}\007' "${token}"`;
  await call("block.run", {
    pane,
    command: `${report("$PTYRA_REPORT", "working")}; sleep 1; ${report("wrong", "blocked")}; sleep 2`,
  });
  await b.wait(s => s.agents.length);
  assert.deepEqual(b.last().agents, [{ pane, name: "claude", state: "working" }]);
  assert.equal(b.last().tree[0].tabs[0].panes[0].state, "working");
  await sleep(1500);
  assert.deepEqual(b.last().agents, [{ pane, name: "claude", state: "working" }]);
  await call("input.release", { pane });
  await prompt(pane);
  await b.wait(s => !s.agents.length);
});

test("answer_only_from_request", async (t) => {
  const f = fixture(t);
  const { call, dir } = await f.startServer();
  const b = f.startBridge();
  const { id } = await call("ask.open", { prompt: "ok?", choices: [
    { label: "yes", keys: "echo picked\r" }, { label: "no", keys: "echo declined\r" },
  ] });
  await b.wait(s => s.asks.length);
  await sleep(2000);
  const commands = async () => (await call("block.list")).map(row => row.command_typed).filter(Boolean);
  assert.deepEqual(await commands(), []);
  await assert.rejects(b.handle("answer", { id, choice: "other" }), /Rejected/);
  assert.deepEqual(await b.handle("answer", { id, choice: "yes" }), { ok: true });
  await b.wait(s => !s.asks.length && s.blocks.some(row => row.command === "echo picked"));
  await assert.rejects(b.handle("answer", { id, choice: "yes" }), /Rejected/);
  assert.deepEqual(await commands(), ["echo picked"]);
  assert.equal(readFileSync(dir + "/pty_in/000000", "utf8"), "echo picked\r");
  const note = await call("ask.open", { prompt: "No buttons" });
  await b.wait(s => s.asks.some(a => a.id === note.id));
  await assert.rejects(b.handle("answer", { id: note.id, choice: "yes" }), /Rejected/);
  assert.equal((await call("ask.list")).find(a => a.id === note.id).state, "open");
});

test("answered_elsewhere_disappears", async (t) => {
  const f = fixture(t);
  const { call } = await f.startServer();
  const b = f.startBridge();
  const { id } = await call("ask.open", { prompt: "ok?", choices: [{ label: "yes", keys: "y" }] });
  await b.wait(s => s.asks.length);
  const { id: client, token } = await call("view.attach", { secret: readFileSync(f.loc.secretPath(), "utf8") });
  await call("view.answer", { client, token, id, choice: "yes" });
  await b.wait(s => !s.asks.length && s.status.server === "running");
  await assert.rejects(b.handle("answer", { id, choice: "yes" }), /Rejected/);
});

test("reports_missing_server", async (t) => {
  const children = [];
  const record = ({ process }) => children.push(process);
  channel("child_process").subscribe(record);
  t.after(() => channel("child_process").unsubscribe(record));
  const b = fixture(t).startBridge();
  await b.wait(s => s.status.server === "down", 1000);
  assert.equal(children.length, 0);
});

test("missing_socket_with_stale_secret_recovers", async (t) => {
  const f = fixture(t);
  const path = f.dir + "/view.secret";
  writeFileSync(path, "stale");
  const b = f.startBridge({ ...f.loc, secretPath: () => path });
  await b.wait(s => s.status.server === "down", 1000);
  await f.startServer();
  await b.wait(s => s.status.server === "running");
});

test("refused_attach_is_reported_once", async (t) => {
  const f = fixture(t);
  await f.startServer();
  const wrong = f.dir + "/wrong";
  writeFileSync(wrong, "0".repeat(32));
  const writes = t.mock.method(Socket.prototype, "write");
  const b = f.startBridge({ ...f.loc, secretPath: () => wrong });
  await b.wait(s => s.status.server === "refused");
  assert.equal(b.last().status.message, "Rejected");
  await sleep(5000);
  assert.equal(b.posts.length, 1);
  assert.equal(writes.mock.calls.filter(c => String(c.arguments[0]).includes('"view.attach"')).length, 1);
});

test("reconnects_after_server_restart", async (t) => {
  const f = fixture(t);
  const first = await f.startServer();
  const b = f.startBridge();
  await b.wait(s => s.status.server === "running");
  const secret = readFileSync(f.loc.secretPath(), "utf8");
  await first.stop();
  await b.wait(s => s.status.server === "down", 2000);
  const second = await f.startServer();
  assert.notEqual(readFileSync(f.loc.secretPath(), "utf8"), secret);
  await second.run("echo back");
  await b.wait(s => s.status.server === "running" && s.blocks.some(row => row.command === "echo back"), 4000);
});

test("state_post_stays_inside_orca_limits", async (t) => {
  const f = fixture(t);
  const command = i => (": " + i + " ").padEnd(2000, "x");
  // 200 commands of 2000 bytes are well past Orca's 256 KiB post limit.
  const server = await f.startServer();
  for (let i = 0; i < 200; i++) {
    await server.run(command(i));
  }
  const { pane } = server;
  const b = f.startBridge();
  await b.wait(s => s.status.server === "running");
  const selected = await b.handle("select", { pane });
  await server.call("ask.open", { prompt: "Still trimmed?" });
  await b.wait(s => s.asks.length);
  for (const state of [selected, ...b.posts.map(p => p.state)]) {
    let objects = 0;
    const json = JSON.stringify(state, (_, value) => {
      if (value && typeof value === "object") objects++;
      return value;
    });
    assert.ok(objects <= 10000 && Buffer.byteLength(json) <= 256 * 1024);
    assert.equal(state.trimmed, true);
    const commands = state.blocks.map(row => row.command).filter(Boolean);
    assert.equal(commands.at(-1), command(199));
    assert.equal(commands[0], command(200 - commands.length));
  }
  assert.equal((await b.handle("search", { pane, query: ": 0 " }))[0].command, command(0));
});

test("posts_are_coalesced_under_rate_limit", async (t) => {
  const f = fixture(t);
  const server = await f.startServer();
  let pane = server.pane;
  const b = f.startBridge();
  await b.wait(s => s.status.server === "running");
  for (let i = 0; i < 300; i++) {
    if (i && i % 30 === 0) {
      const next = await server.call("pane.create");
      await server.prompt(next.id);
      await b.handle("select", { pane: next.id });
      await server.call("pane.close", { pane });
      pane = next.id;
    }
    await server.run(": " + i, pane);
  }
  await b.wait(s => s.blocks.some(row => row.command === ": 299" && row.exit === 0));
  const { posts } = b;
  for (let i = 1; i < posts.length; i++) {
    assert.ok(posts[i].time - posts[i - 1].time >= 250);
    assert.notDeepEqual(posts[i].state, posts[i - 1].state);
    if (i >= 50) assert.ok(posts[i].time - posts[i - 50].time >= 10000);
  }
});

test("hello_returns_current_state", async (t) => {
  const f = fixture(t);
  await f.startServer();
  const b = f.startBridge();
  await b.wait(s => s.status.server === "running");
  assert.deepEqual(await b.handle("hello", {}), b.last());
});
