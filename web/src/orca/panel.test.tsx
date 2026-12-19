import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import type { Agent, Ask, Block, TreeNode } from "../source.ts";
import { Panel } from "./panel.tsx";

afterEach(() => {
  cleanup();
});

type Status = { server: "running" | "down" | "refused"; message?: string };

type State = {
  status: Status;
  tree: TreeNode[];
  agents: Agent[];
  asks: Ask[];
  pane?: string;
  blocks: Block[];
  trimmed: boolean;
};

type Request = { name: string; input: unknown };

function runningState(overrides: Partial<State> = {}): State {
  return {
    status: { server: "running" },
    tree: [
      {
        workspace: "main",
        tabs: [
          {
            id: "tab-1",
            title: "shell",
            panes: [
              { id: "pane-1", occupant: "builder", state: "unknown" },
              { id: "pane-2" },
            ],
          },
        ],
      },
    ],
    agents: [{ name: "builder", pane: "pane-1", state: "unknown" }],
    asks: [
      {
        id: "ask-1",
        pane: "pane-1",
        occupant: "builder",
        prompt: "Allow the write?",
        choices: ["yes", "no"],
      },
    ],
    pane: "pane-1",
    blocks: [
      {
        id: "b1",
        pane: "pane-1",
        command: "echo hello",
        exit: 0,
        durationMs: 12,
        via: "keyboard",
        principal: "mike",
        state: "finished",
      },
    ],
    trimmed: false,
    ...overrides,
  };
}

function fakePlugin(initial: State) {
  const requests: Request[] = [];
  const handlers = new Map<string, Set<(payload: unknown) => void>>();
  let current = initial;
  let answerError: Error | null = null;

  const plugin = {
    requests,
    emit(state: State) {
      current = state;
      for (const handler of handlers.get("state") ?? []) {
        handler(state);
      }
    },
    failAnswer(error: Error) {
      answerError = error;
    },
    async request(name: string, input: unknown) {
      requests.push({ name, input });
      if (name === "hello") {
        return current;
      }
      if (name === "select") {
        const pane = (input as { pane: string }).pane;
        current = { ...current, pane };
        return current;
      }
      if (name === "answer") {
        if (answerError) {
          throw answerError;
        }
        return { ok: true };
      }
      if (name === "search") {
        return current.blocks;
      }
      if (name === "openApp") {
        return { ok: true };
      }
      throw new Error(`unknown request ${name}`);
    },
    on(name: string, handler: (payload: unknown) => void) {
      const set = handlers.get(name) ?? new Set();
      set.add(handler);
      handlers.set(name, set);
      return {
        dispose() {
          set.delete(handler);
        },
      };
    },
  };
  return plugin;
}

describe("orca panel", () => {
  it("panel_asks_for_state_on_mount", async () => {
    const plugin = fakePlugin(runningState());
    render(<Panel plugin={plugin} />);

    await waitFor(() => {
      expect(plugin.requests.filter((item) => item.name === "hello")).toEqual([
        { name: "hello", input: {} },
      ]);
    });
    expect(await screen.findByText("echo hello")).toBeVisible();
    expect(screen.getByTestId("ask-banner")).toHaveTextContent("Allow the write?");
    expect(screen.getByTestId("navigator")).toHaveTextContent("builder");
  });

  it("only_ask_buttons_answer", async () => {
    const user = userEvent.setup();
    const plugin = fakePlugin(runningState());
    render(<Panel plugin={plugin} />);
    await screen.findByTestId("ask-banner");

    await user.keyboard("yes{Enter}");
    await user.click(screen.getByTestId("history"));
    await user.click(screen.getByTestId("navigator"));
    await user.click(screen.getByTestId("ask-banner").querySelector("span")!);
    expect(plugin.requests.filter((item) => item.name === "answer")).toEqual([]);

    await user.click(screen.getByRole("button", { name: "yes" }));
    expect(plugin.requests.filter((item) => item.name === "answer")).toEqual([
      { name: "answer", input: { id: "ask-1", choice: "yes" } },
    ]);
  });

  it("unknown_agent_stays_unknown", async () => {
    const plugin = fakePlugin(runningState());
    render(<Panel plugin={plugin} />);

    const marks = await screen.findAllByTestId("agent-state-builder");
    expect(marks.length).toBeGreaterThan(0);
    for (const mark of marks) {
      expect(mark).toHaveAttribute("data-state", "unknown");
      expect(mark).toHaveTextContent("unknown");
      expect(mark.className).not.toMatch(/\bidle\b/);
      expect(mark.className).not.toMatch(/\bdone\b/);
    }
  });

  it("stale_answer_shows_error", async () => {
    const user = userEvent.setup();
    const plugin = fakePlugin(runningState());
    plugin.failAnswer(new Error("UnknownAsk"));
    render(<Panel plugin={plugin} />);
    await screen.findByTestId("ask-banner");

    await user.click(screen.getByRole("button", { name: "yes" }));
    expect(await screen.findByText("UnknownAsk")).toBeVisible();
    expect(screen.getByTestId("ask-banner")).toHaveTextContent("Allow the write?");

    await user.click(screen.getByRole("button", { name: /pane-2/ }));
    await waitFor(() => {
      expect(plugin.requests.some((item) => item.name === "select")).toBe(true);
    });
    expect(screen.getByTestId("navigator")).toBeVisible();
  });

  it("server_down_offers_the_app", async () => {
    const user = userEvent.setup();
    const plugin = fakePlugin(
      runningState({
        status: { server: "down" },
        tree: [],
        agents: [],
        asks: [],
        blocks: [],
        pane: undefined,
      }),
    );
    render(<Panel plugin={plugin} />);

    expect(await screen.findByText("ptyra is not running")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Open ptyra" }));
    expect(plugin.requests.filter((item) => item.name === "openApp")).toEqual([
      { name: "openApp", input: {} },
    ]);
  });

  it("server_down_hides_stale_sections", async () => {
    const plugin = fakePlugin(runningState());
    render(<Panel plugin={plugin} />);
    expect(await screen.findByText("echo hello")).toBeVisible();

    act(() => {
      plugin.emit(
        runningState({
          status: { server: "down" },
          tree: [],
          agents: [],
          asks: [],
          blocks: [],
          pane: undefined,
        }),
      );
    });

    expect(await screen.findByText("ptyra is not running")).toBeVisible();
    expect(screen.queryByTestId("needs-you")).toBeNull();
    expect(screen.queryByTestId("navigator")).toBeNull();
    expect(screen.queryByText(/history/i)).toBeNull();
    expect(screen.queryByText("echo hello")).toBeNull();
  });

  it("refused_shows_message", async () => {
    const plugin = fakePlugin(
      runningState({
        status: {
          server: "refused",
          message: "views cannot attach from inside a ptyra pane",
        },
        tree: [],
        agents: [],
        asks: [],
        blocks: [],
        pane: undefined,
      }),
    );
    render(<Panel plugin={plugin} />);

    expect(await screen.findByText("views cannot attach from inside a ptyra pane")).toBeVisible();
    expect(screen.queryByRole("button", { name: "Open ptyra" })).toBeNull();
  });
});
