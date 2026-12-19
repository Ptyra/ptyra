import { readFileSync } from "node:fs";
import { expect, intent, steps } from "intended";
import { panel } from "./support.ts";

intent("the panel sees the server's panes and history")
  .given(panel)
  .when("a command finishes", async ({ run, posted, request, pane }) => {
    const command = "echo e2e-history";
    await run(command);
    const state = await posted("completed echo", s => s.blocks.some(b => b.command === command && b.exit === 0));
    const found = await request("search", { pane, query: "e2e-history" });
    return { command, state, found };
  })
  .then("the tree and history identify the pane", ({ state, pane, command }) => {
    expect(state.tree[0].tabs[0].panes[0].id).toBe(pane);
    expect(state.blocks.find(b => b.command === command)).toMatchObject({ pane, exit: 0 });
  })
  .and("search returns that command", ({ found, command, pane }) => {
    expect(found).toMatchObject([{ command, pane, exit: 0 }]);
  });

const ask = steps("an open ask with two choices", it => it.given(panel)
  .and("the panel lists both choices", async ({ call, pane, posted }) => {
    const choices = [{ label: "yes", keys: ": e2e-yes\r" }, { label: "no", keys: ": e2e-no\r" }];
    const { id }: { id: string } = await call("ask.open", { pane, prompt: "Proceed?", choices });
    const state = await posted("the open ask", s => s.asks.some(a => a.id === id));
    expect(state.asks).toEqual([{ id, pane, prompt: "Proceed?", choices: ["yes", "no"] }]);
    return { id };
  }));

intent("only the answer request answers an ask, once")
  .given(ask)
  .when("the user selects the pane and searches", async ({ pane, request, call }) => {
    await request("select", { pane });
    await request("search", { pane, query: "e2e" });
    return { before: await call("ask.list") };
  })
  .when.catching("the user tries an undeclared choice", ({ request, id }) =>
    request("answer", { id, choice: "other" }))
  .when("the user answers yes", async ({ error, request, id, posted }) => {
    const result = await request("answer", { id, choice: "yes" });
    await posted("ask closed and yes completed", s => !s.asks.length &&
      s.blocks.some(b => b.command === ": e2e-yes" && b.exit === 0));
    return { undeclared: error, result };
  })
  .when.catching("the same answer is sent again", ({ request, id }) =>
    request("answer", { id, choice: "yes" }))
  .then("select and search left the ask open", ({ before, id }) => {
    expect(before).toMatchObject([{ id, state: "open" }]);
  })
  .and("only the first declared answer succeeded", ({ undeclared, result, error }) => {
    expect(String(undeclared)).toBe("Error: Rejected");
    expect(result).toEqual({ ok: true });
    expect(String(error)).toBe("Error: Rejected");
  })
  .and("only the yes command and its exact keys were written once", async ({ call, pane, state }) => {
    const blocks: { command_typed: string }[] = await call("block.list", { pane });
    expect(blocks.map(b => b.command_typed).filter(Boolean)).toEqual([": e2e-yes"]);
    expect(readFileSync(state + "/pty_in/000000", "utf8")).toBe(": e2e-yes\r");
  });

intent("an ask answered in another view leaves the panel")
  .given(ask)
  .when("a second view answers", async ({ call, loc, id, posts }) => {
    const { id: client, token } = await call("view.attach", { secret: readFileSync(loc.secretPath(), "utf8") });
    const index = posts.length;
    await call("view.answer", { client, token, id, choice: "no" });
    return { index };
  })
  .then("the next running state has no asks", async ({ posts, posted, index }) => {
    await posted("another post", () => posts.length > index);
    expect(posts[index].payload).toMatchObject({ status: { server: "running" }, asks: [] });
  });

intent("an agent that has not reported stays unknown")
  .given(panel)
  .when.catching("the wait for an occupant report expires", ({ call, pane }) =>
    call("occupant.start", { pane, name: "quiet", command: "sleep 10", timeout: 50 }))
  .then("the server timed out", ({ error }) => expect(String(error)).toBe("Error: Timeout"))
  .and("every post with the agent shows unknown", async ({ posted, posts, pane }) => {
    await posted("quiet in the agent list", s => s.agents.some(a => a.name === "quiet"));
    for (const agent of posts.flatMap(p => p.payload.agents)) {
      expect(agent).toEqual({ name: "quiet", pane, state: "unknown" });
    }
  });

intent("a stopped server shows as not running and comes back")
  .given(panel)
  .when("the server stops", async ({ stop, posted }) => {
    await stop();
    await posted("down", s => s.status.server === "down", 2000);
  })
  .when("the server restarts in the same home", async ({ start }) => { await start(); })
  .then("the same worker posts the original pane again", async ({ posted, pane }) => {
    const state = await posted("running again", s => s.status.server === "running", 4000);
    expect(state.tree[0].tabs[0].panes[0].id).toBe(pane);
  });
