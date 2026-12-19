import { execFile, spawn } from "node:child_process";
import { once } from "node:events";
import { readFileSync, realpathSync } from "node:fs";
import { connect } from "node:net";
import { dirname, join } from "node:path";
import { createInterface } from "node:readline";
import { setTimeout as sleep } from "node:timers/promises";
import { promisify } from "node:util";

export function location(env = process.env, platform = process.platform) {
  const root = platform === "darwin"
    ? join(env.HOME, "Library/Application Support")
    : env.XDG_RUNTIME_DIR ?? `/run/user/${process.getuid()}`;
  const control = join(root, "ptyra", "ptyra.sock");
  return {
    control,
    secretPath: () => join(dirname(realpathSync(control + ".pid")), "view.secret"),
  };
}

async function openApp() {
  if (process.platform === "darwin") {
    await promisify(execFile)("open", ["-a", "ptyra"]);
  } else {
    const child = spawn("ptyra-desktop", [], { detached: true, stdio: "ignore" });
    await once(child, "spawn");
    child.unref();
  }
  return { ok: true };
}

async function rpc(path, account, connection) {
  const socket = connect({ path, signal: connection.signal });
  const reader = createInterface({ input: socket, crlfDelay: Infinity });
  const lines = reader[Symbol.asyncIterator]();
  socket.on("close", () => {
    reader.close();
    connection.abort();
  });

  async function exchange(request) {
    if (socket.destroyed) throw new Error("server closed");
    socket.setTimeout(5000);
    socket.write(JSON.stringify(request) + "\n");
    const { value, done } = await lines.next();
    socket.setTimeout(0);
    if (done) throw new Error("server closed");
    const { result, error } = JSON.parse(value);
    if (error?.data === "pane_origin") {
      throw new Error("Rejected: views cannot attach from inside a ptyra pane. Start Orca outside ptyra.");
    }
    if (error) throw new Error(error.message ?? error);
    return result;
  }

  socket.on("timeout", () => socket.destroy());
  await once(socket, "connect");
  if (account) await exchange({ account });
  // Each connection replies in order. Keep overlapping panel requests paired with their lines.
  let tail = Promise.resolve();
  let id = 0;
  return (method, params) => {
    const reply = tail.then(() => exchange({ jsonrpc: "2.0", id: ++id, method, params }));
    tail = reply.catch(() => {});
    return reply;
  };
}

function dashboard(frame) {
  // An occupant's state wins over the pane's reported agent (M44).
  const agents = frame.tree.flatMap(p => p.occupants.length
    ? p.occupants.map(a => ({ pane: p.id, name: a.name, state: a.state ?? "unknown" }))
    : p.agent ? [{ pane: p.id, name: p.agent.name, state: p.agent.state }] : []);
  const workspaces = new Map();
  for (const { id, title, workspace } of frame.layout.tabs) {
    const panes = [];
    for (const p of frame.layout.panes) {
      if (p.tab !== id) continue;
      const info = frame.panes.find(row => row.id === p.id);
      if (!info) continue;
      const agent = agents.find(a => a.pane === p.id);
      const pane = { id: p.id };
      if (info.cwd != null) pane.cwd = info.cwd;
      if (agent) Object.assign(pane, { occupant: agent.name, state: agent.state });
      panes.push(pane);
    }
    if (!workspaces.has(workspace)) workspaces.set(workspace, { workspace, tabs: [] });
    workspaces.get(workspace).tabs.push({ id, title: title ?? id, panes });
  }
  const asks = frame.asks.map(({ id, pane, occupant, prompt, choices }) => ({
    id, pane, ...(occupant != null && { occupant }), prompt, choices,
  }));
  return { status: { server: "running" }, tree: [...workspaces.values()], agents, asks, pane: frame.shown };
}

async function blocks(call, pane, query = "") {
  const rows = await call("block.list", { pane });
  return rows.filter(b => !query || (!b.fullscreen && b.command_typed?.includes(query)))
    .map(b => ({
      id: b.id, pane, command: b.command_typed ?? "", exit: b.exit_code ?? null,
      durationMs: b.duration_ms ?? null, via: b.via ?? "", principal: b.principal ?? "", state: b.state,
    }));
}

function empty(status) {
  return { status, tree: [], agents: [], asks: [], blocks: [], trimmed: false };
}

// Blocks are flat objects, ordered oldest first. Include JSON separators in the budget.
function newest(rows, bytes, objects) {
  let start = rows.length;
  while (start && objects-- > 0) {
    bytes -= Buffer.byteLength(JSON.stringify(rows[start - 1])) + Number(start < rows.length);
    if (bytes < 0) break;
    start--;
  }
  return rows.slice(start);
}

function bounded(state, rows, alreadyTrimmed = false) {
  const base = { ...state, blocks: [], trimmed: false };
  let objects = 10000;
  const json = JSON.stringify(base, (_, value) => {
    if (value && typeof value === "object") objects--;
    return value;
  });
  const bytes = 256 * 1024 - Buffer.byteLength(json);
  if (bytes < 0 || objects < 0) {
    return { ...empty({ server: "running", message: "Dashboard too large for Orca. Open ptyra." }), trimmed: true };
  }
  base.blocks = newest(rows, bytes, objects);
  base.trimmed = alreadyTrimmed || base.blocks.length < rows.length;
  return base;
}

export function createBridge({ location, post, log }) {
  let state = empty({ server: "down" });
  let task, connection, session, timer, lastJSON;
  let nextPost = 0;

  function flush() {
    timer = undefined;
    if (performance.now() < nextPost) {
      schedule();
      return;
    }
    const json = JSON.stringify(state);
    if (json === lastJSON) return;
    post("state", state);
    lastJSON = json;
    nextPost = performance.now() + 250;
  }

  function schedule() {
    timer ??= setTimeout(flush, Math.max(0, Math.ceil(nextPost - performance.now())));
  }

  function update(next) {
    state = next;
    schedule();
    return state;
  }

  async function follow(link) {
    const path = location.secretPath();
    const secret = readFileSync(path, "utf8");
    let account;
    try {
      account = readFileSync(join(dirname(path), "account"), "utf8").trim();
    } catch (err) {
      if (err.code !== "ENOENT") throw err;
    }
    const call = await rpc(location.control, account, link);
    const { id: client, token } = await call("view.attach", { secret });
    const frames = await rpc(location.control, account, link);
    session = { call, view: { client, token }, selection: 0 };
    let after, since;
    for (;;) {
      const selection = session.selection;
      const frame = await frames("view.frame", { client, after });
      const events = await frames("events.subscribe", { filter: "blocks", since });
      const refresh = since == null || frame.shown !== state.pane || events.events?.length > 0;
      if (!refresh && after === frame.version) continue;
      const rows = refresh ? await blocks(frames, frame.shown) : state.blocks;
      // A select on the other socket may have overtaken this frame.
      if (selection !== session.selection) {
        after = undefined;
        continue;
      }
      since = events.cursor;
      after = frame.version;
      update(bounded(dashboard(frame), rows, !refresh && state.trimmed));
    }
  }

  async function run() {
    while (connection) {
      const link = connection;
      try {
        await follow(link);
      } catch (err) {
        if (connection !== link) return;
        if (!session && err.message.startsWith("Rejected")) {
          update(empty({ server: "refused", message: err.message }));
          return;
        }
        if (!link.signal.aborted && !["ENOENT", "ECONNREFUSED"].includes(err.code)) {
          log(`ptyra connection failed: ${err.code ?? err.message}`);
        }
        update(empty({ server: "down" }));
      } finally {
        session = undefined;
        link.abort();
      }
      if (connection !== link) return;
      connection = new AbortController();
      await sleep(1000, undefined, { signal: connection.signal }).catch(() => {});
    }
  }

  async function handle(name, input) {
    if (name === "hello") return state;
    if (name === "openApp") return openApp();
    if (!session || state.status.server !== "running") throw new Error("ptyra is not running");
    const { call, view } = session;
    if (name === "answer") {
      const { id, choice } = input;
      if (!state.asks.some(a => a.id === id && a.choices.includes(choice))) throw new Error("Rejected");
      await call("view.answer", { ...view, id, choice });
      return { ok: true };
    }
    const { pane, query } = input;
    if (typeof pane !== "string") throw new Error("UnknownPane");
    if (name === "select") {
      await call("view.show", { ...view, pane });
      const rows = await blocks(call, pane);
      if (session?.call !== call) throw new Error("server closed");
      session.selection++;
      return update(bounded({ ...state, pane }, rows));
    }
    if (name === "search" && typeof query === "string") {
      return newest(await blocks(call, pane, query), 1024 * 1024 - 2, 9999);
    }
    throw new Error("Rejected");
  }

  return {
    start() {
      if (task) return;
      connection = new AbortController();
      task = run();
    },
    async stop() {
      connection?.abort();
      connection = undefined;
      await task;
      clearTimeout(timer);
      task = timer = lastJSON = undefined;
      state = empty({ server: "down" });
    },
    handle,
  };
}
