import { execFile, spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { promisify } from "node:util";
import { expect, intent } from "intended";
import { home, host, panel, root, server } from "./support.ts";

intent("an attach from inside a pane is refused once")
  .given(server)
  .when("the pane launches the worker", async ({ env, call, pane }, t) => {
    const output = env.HOME + "/posts";
    const quote = (path: string) => "'" + path.replaceAll("'", "'\\''") + "'";
    const command = `${quote(process.execPath)} ${quote(host)} > ${output}`;
    await call("block.run", { pane, command });
    const messages = () => {
      const text = existsSync(output) ? readFileSync(output, "utf8") : "";
      return text.split("\n").slice(0, -1).map(line => JSON.parse(line));
    };
    const status = await t.waitFor(() => {
      const last = messages().at(-1);
      if (!last?.payload) throw new Error(`expected refusal, last post: ${JSON.stringify(last)}`);
      return last.payload.status;
    }, 5000);
    return { status, messages };
  })
  .and("the host stays alive for three retry intervals", async ({ messages, call, pane }, t) => {
    const until = performance.now() + 3000;
    await t.waitUntil(() => performance.now() >= until || messages().length > 2, 4000);
    await call("pane.send_keys", { pane, keys: '{"name":"hello","input":{}}\r\x04' });
    await t.waitFor(() => {
      const last = messages().at(-1);
      if (!last?.result) throw new Error(`expected hello response, last post: ${JSON.stringify(last)}`);
    }, 3000);
  })
  .then("the host reports the pane-origin rejection", ({ status }) => {
    expect(status.server).toBe("refused");
    expect(status.message).toMatch(/^Rejected: views cannot attach from inside a ptyra pane/);
  })
  .and("there was one attach and one post", ({ messages }) => {
    expect(messages().filter(m => m.attach)).toHaveLength(1);
    expect(messages().filter(m => m.name === "state")).toHaveLength(1);
  });

intent("posts stay inside Orca's limits")
  .given(panel)
  .when("commands and asks together exceed the post budget", async ({ run, call, pane, posted }) => {
    const commands = Array.from({ length: 60 }, (_, i) => `: ${i} `.padEnd(480, "x"));
    for (const command of commands) await run(command);
    for (let i = 0; i < 60; i++) await call("ask.open", { pane, prompt: `ask ${i} `.padEnd(4000, "?") });
    const final = await posted("all 60 asks", s => s.asks.length === 60);
    return { commands, final };
  })
  .then("every post fits the size, object, depth and rolling rate limits", ({ posts }) => {
    for (const [i, post] of posts.entries()) {
      expect(post.bytes).toBeLessThanOrEqual(256 * 1024);
      let objects = 0;
      function visit(value: unknown, depth: number) {
        expect(depth).toBeLessThanOrEqual(100);
        if (value && typeof value === "object") {
          objects++;
          for (const child of Object.values(value)) visit(child, depth + 1);
        }
      }
      visit(post.payload, 1);
      expect(objects).toBeLessThanOrEqual(10_000);
      if (i >= 50) expect(post.time - posts[i - 50].time).toBeGreaterThanOrEqual(10_000);
    }
  })
  .and("the panel flags trimming and keeps the newest commands", ({ commands, final, posts }) => {
    for (const { payload } of posts) {
      const first = payload.blocks.find(b => b.command);
      if (first && first.command !== commands[0]) expect(payload.trimmed).toBe(true);
    }
    const kept = final.blocks.map(b => b.command).filter(Boolean);
    expect(kept.length).toBeGreaterThan(0);
    expect(kept.length).toBeLessThan(commands.length);
    expect(kept).toEqual(commands.slice(-kept.length));
    expect(final.trimmed).toBe(true);
  });

const exec = promisify(execFile);

intent("the packaged plugin validates", { uses: ["package"], timeout: 180_000 })
  .given("the Orca CLI is on PATH", (_, t) => {
    if (spawnSync("/bin/sh", ["-c", "command -v orca"]).status !== 0) t.skip();
    return { options: { cwd: root, env: home(t), signal: t.signal } };
  })
  .when("the plugin is packaged", async ({ options }) => {
    await exec("scripts/orca-plugin.sh", [], options);
  })
  .then("Orca accepts the package", async ({ options }) => {
    await exec("orca", ["plugin", "validate", "target/orca-plugin"], options);
  });
