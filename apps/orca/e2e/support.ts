import { spawn, type ChildProcess } from "node:child_process";
import { EventEmitter, once } from "node:events";
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { connect } from "node:net";
import { dirname, join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { inspect } from "node:util";
import { step, steps, type Tools } from "intended";
import type { OrcaState } from "../../../web/src/orca/orca-source.ts";
import { location } from "../worker/bridge.mjs";

export const root = resolve(import.meta.dirname, "../../..");
export const host = join(import.meta.dirname, "host.mjs");

export function home(t: Tools) {
  const HOME = mkdtempSync("/tmp/po-");
  t.cleanup(() => rmSync(HOME, { recursive: true, force: true }));
  return { HOME, XDG_RUNTIME_DIR: HOME, PATH: process.env.PATH, SHELL: "/bin/bash", PTYRA_SKIP_USER_RC: "1" };
}

async function stop(child: ChildProcess) {
  if (!child.pid || child.exitCode !== null || child.signalCode) return;
  const exited = once(child, "exit");
  if (child.stdin) child.stdin.end();
  else child.kill("SIGTERM");
  const timer = setTimeout(() => child.kill("SIGKILL"), 3000);
  try {
    await exited;
  } finally {
    clearTimeout(timer);
  }
}

export const server = step("an isolated desktop server", async (_, t) => {
  const env = home(t);
  const loc = location(env);
  if (!loc.control.startsWith(env.HOME + "/")) throw new Error("expected an isolated control socket");
  const grid = dirname(loc.control);
  const state = process.platform === "darwin" ? grid : join(env.HOME, ".local/state/ptyra");
  for (const dir of [grid, state]) mkdirSync(dir, { recursive: true, mode: 0o700 });

  async function start() {
    const child = spawn(join(root, "target/debug/ptyra"), ["serve"], {
      cwd: env.HOME, detached: true, stdio: ["ignore", "ignore", "inherit"],
      env: { ...env, PTYRA_SOCKET: loc.control, PTYRA_GRID_DIR: grid, PTYRA_STATE: state },
    });
    t.cleanup(() => stop(child));
    await once(child, "spawn");
    const socket = await t.waitFor(async () => {
      const socket = connect(loc.control);
      await once(socket, "connect");
      return socket;
    }, { timeout: 60_000, interval: 20, message: "waiting for ptyra control socket" });
    t.cleanup(() => socket.destroy());
    const reader = createInterface({ input: socket });
    const lines = reader[Symbol.asyncIterator]();
    socket.on("timeout", () => socket.destroy());
    socket.on("close", () => reader.close());
    let id = 0;
    async function call(method: string, params = {}) {
      socket.setTimeout(7000);
      socket.write(JSON.stringify({ jsonrpc: "2.0", id: ++id, method, params }) + "\n");
      const line = await lines.next();
      socket.setTimeout(0);
      if (line.done) throw new Error(`no reply to ${method}`);
      const { result, error } = JSON.parse(line.value);
      if (error) throw new Error(error.message);
      return result;
    }
    const [{ id: pane }]: { id: string }[] = await call("pane.list");
    async function prompt() {
      if (!(await call("pane.wait_for", { pane, until: "prompt", timeout: 5000 })).ready)
        throw new Error(`expected a shell prompt in ${pane}`);
    }
    await prompt();
    async function run(command: string) {
      const { block, timed_out } = await call("block.run", { pane, command, wait: true, timeout: 5000 });
      await call("input.release", { pane });
      if (timed_out) throw new Error(`expected command to finish: ${command}`);
      await prompt();
      if (block.exit_code !== 0) throw new Error(`command failed: ${command}`);
    }
    return { call, pane, run, stop: () => stop(child) };
  }
  return { env, loc, state, start, ...await start() };
});

type Post = { name: string; payload: OrcaState; time: number; bytes: number };

export const panel = steps("a connected Orca panel", it => it.given(server)
  .and("the activated worker in its own process", async ({ env }, t) => {
    const child = spawn(process.execPath, [host], { cwd: env.HOME, env, stdio: ["pipe", "pipe", "inherit"] });
    t.cleanup(() => stop(child));
    await once(child, "spawn");
    const posts: Post[] = [];
    const events = new EventEmitter<{ post: [Post] }>();
    const replies: { result?: unknown; error?: string }[] = [];
    let sent = 0;
    createInterface({ input: child.stdout }).on("line", line => {
      const message = JSON.parse(line);
      if (message.name) {
        posts.push(message);
        events.emit("post", message);
      } else replies.push(message);
    });
    const last = () => posts.at(-1)?.payload;
    const describe = () => inspect(last(), { depth: 7, maxArrayLength: 4, maxStringLength: 100 });
    t.cleanup(({ status }) => {
      if (status !== "passed") console.error("Last post", describe());
    });
    async function posted(expected: string, matches: (s: OrcaState) => boolean, timeout = 5000) {
      return t.waitFor(() => {
        const s = last();
        if (!s || !matches(s)) throw new Error(`expected ${expected}, last post: ${describe()}`);
        return s;
      }, { timeout, interval: 20 });
    }
    async function request(name: string, input: unknown, options?: { timeoutMs?: number }) {
      // The host replies in order even when keystrokes start overlapping searches.
      const index = sent++;
      child.stdin.write(JSON.stringify({ name, input }) + "\n");
      const reply = await t.waitFor(() => {
        const next = replies[index];
        if (!next) throw new Error(`expected ${name} reply, last post: ${describe()}`);
        return next;
      }, { timeout: options?.timeoutMs ?? 5000, interval: 10 });
      if (reply.error) throw new Error(reply.error);
      return reply.result;
    }
    await posted("running", s => s.status.server === "running");
    return { posts, posted, request, events };
  }));
