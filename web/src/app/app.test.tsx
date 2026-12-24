import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import { createMockSource } from "../mock-source.ts";
import type { Agent, Ask, Block, PtyraSource, Status, TreeNode } from "../source.ts";
import { stubSource } from "../stub-source.ts";
import { App } from "./App.tsx";
import { HistoryDrawer } from "./HistoryDrawer.tsx";

afterEach(() => {
  cleanup();
});

type Listener = Parameters<PtyraSource["subscribe"]>[0];

function spySource(base: PtyraSource = createMockSource()): PtyraSource & {
  calls: { show: string[]; answer: { id: string; choice: string }[]; sendKeys: string[]; paste: string[]; restart: number };
} {
  const calls = {
    show: [] as string[],
    answer: [] as { id: string; choice: string }[],
    sendKeys: [] as string[],
    paste: [] as string[],
    restart: 0,
  };
  return {
    ...base,
    calls,
    subscribe: (listener) => base.subscribe(listener),
    async show(pane) {
      calls.show.push(pane);
      await base.show?.(pane);
    },
    async openTile(pane) {
      calls.show.push(pane);
      await base.openTile(pane);
    },
    async sendKeys(pane, keys) {
      calls.sendKeys.push(keys);
      await base.sendKeys(pane, keys);
    },
    async paste(pane, text) {
      calls.paste.push(text);
      await base.paste(pane, text);
    },
    async answer(pane, askId, choice) {
      calls.answer.push({ id: askId, choice });
      await base.answer(pane, askId, choice);
    },
    async restart() {
      calls.restart += 1;
      await base.restart?.();
    },
  };
}

function staticSource(payload: {
  tree?: TreeNode[];
  asks?: Ask[];
  blocks?: Block[];
  agents?: Agent[];
  status?: Status;
  shown?: string;
}): PtyraSource & { emit: (next: typeof payload) => void; showCalls: number } {
  const listeners = new Set<Listener>();
  let current = payload;
  const source: PtyraSource & { emit: (next: typeof payload) => void; showCalls: number } = {
    ...stubSource(),
    showCalls: 0,
    subscribe(listener) {
      listeners.add(listener);
      listener(current);
      return () => {
        listeners.delete(listener);
      };
    },
    emit(next) {
      current = { ...current, ...next };
      for (const listener of listeners) {
        listener(current);
      }
    },
    async show() {
      source.showCalls += 1;
    },
    async openTile() {
      source.showCalls += 1;
    },
    async searchBlocks() {
      return current.blocks ?? [];
    },
  };
  return source;
}

describe("desktop app UI", () => {
  it("toggles_hide_and_show_panels_and_persist", async () => {
    const user = userEvent.setup();
    const saved: { navigator: boolean; history: boolean }[] = [];
    const source = spySource();
    const { unmount } = render(
      <App
        source={source}
        panels={{ navigator: true, history: true }}
        onPanelsChange={(panels) => saved.push(panels)}
      />,
    );

    expect(screen.getByTestId("navigator")).toBeVisible();
    expect(screen.getByTestId("history")).toBeVisible();

    await user.click(screen.getByTitle("Show or hide the left panel"));
    expect(screen.queryByTestId("navigator")).toBeNull();
    expect(saved.at(-1)).toEqual({ navigator: false, history: true });

    await user.click(screen.getByTitle("Show or hide the bottom panel"));
    expect(screen.queryByTestId("history")).toBeNull();
    expect(saved.at(-1)).toEqual({ navigator: false, history: false });

    unmount();
    render(
      <App
        source={spySource()}
        panels={saved.at(-1)}
        onPanelsChange={(panels) => saved.push(panels)}
      />,
    );
    expect(screen.queryByTestId("navigator")).toBeNull();
    expect(screen.queryByTestId("history")).toBeNull();

    await user.click(screen.getByTitle("Show or hide the left panel"));
    expect(screen.getByTestId("navigator")).toBeVisible();
  });

  it("hidden_navigator_still_shows_ask_banner_and_tab_dot", async () => {
    const user = userEvent.setup();
    render(
      <App source={createMockSource()} panels={{ navigator: true, history: true }} />,
    );

    expect(screen.getByTestId("ask-banner")).toHaveTextContent("Allow the write?");
    await user.click(screen.getByTitle("Show or hide the left panel"));
    expect(screen.queryByTestId("navigator")).toBeNull();
    expect(screen.getByTestId("ask-banner")).toHaveTextContent("Allow the write?");
    expect(screen.getByTestId("tab-tab-1")).toHaveAttribute("data-needs-you", "true");
  });

  it("ask_banner_shows_only_over_its_own_pane", async () => {
    const user = userEvent.setup();
    render(<App source={createMockSource()} panels={{ navigator: true, history: true }} />);
    expect(screen.getByTestId("ask-banner")).toHaveTextContent("Allow the write?");
    // pane-2 has no ask: the banner must not offer pane-1's question over it.
    await user.click(screen.getByRole("button", { name: /pane-2/ }));
    await waitFor(() => expect(screen.queryByTestId("ask-banner")).toBeNull());
  });

  it("ask_is_answered_only_by_its_buttons", async () => {
    const user = userEvent.setup();
    const source = spySource();
    render(<App source={source} panels={{ navigator: true, history: true }} />);

    const input = screen.getByTestId("pane-input");
    input.focus();
    await user.keyboard("Yes{Enter}");
    await user.click(input);
    const paste = new Event("paste", { bubbles: true });
    Object.defineProperty(paste, "clipboardData", {
      value: { getData: () => "Yes" },
    });
    input.dispatchEvent(paste);
    expect(source.calls.answer).toEqual([]);

    const tile = screen.getByTestId("ask-banner").closest<HTMLElement>(".tile")!;
    expect(tile.style.getPropertyValue("--accent")).toBe("#ff5263");
    const dot = screen.getByTestId("navigator").querySelector(".pane.on .dot");
    expect(dot).toHaveStyle({ backgroundColor: "#ff5263" });
    // Needs you names the pane as the tree does, not by its id.
    expect(screen.getByText(/^Ask · /)).toHaveTextContent(/^Ask · builder$/);
    await user.click(screen.getByRole("button", { name: "Yes" }));
    expect(source.calls.answer).toEqual([{ id: "ask-1", choice: "Yes" }]);
    await waitFor(() => expect(screen.queryByTestId("ask-banner")).toBeNull());
    expect(screen.queryByText(/^Ask · /)).toBeNull();
    expect(dot).toHaveStyle({ backgroundColor: tile.style.getPropertyValue("--accent") });
  });

  it("unknown_agent_is_not_styled_idle", () => {
    render(<App source={createMockSource()} panels={{ navigator: true, history: true }} />);
    const marks = screen.getAllByTestId("agent-state-builder");
    expect(marks.length).toBeGreaterThan(0);
    for (const mark of marks) {
      expect(mark).toHaveAttribute("data-state", "unknown");
      expect(mark).not.toHaveAttribute("data-state", "idle");
      expect(mark.className).not.toMatch(/\bidle\b/);
      expect(mark).toHaveTextContent("unknown");
    }
  });

  it("prompt_that_never_ran_is_not_history", () => {
    const blocks: Block[] = [
      { id: "1", pane: "p1", command: "", exit: null, durationMs: null, via: "api", principal: "", state: "aborted" },
      { id: "2", pane: "p1", command: "", exit: 0, durationMs: 40, via: "client", principal: "", state: "finished" },
      { id: "3", pane: "p1", command: "make", exit: null, durationMs: 900, via: "client", principal: "", state: "aborted" },
    ];
    render(<HistoryDrawer source={createMockSource()} pane="p1" blocks={blocks} />);
    expect(screen.getAllByText("no command")).toHaveLength(1);
    expect(screen.getByText("no command")).toHaveClass("cmd", "none");
    expect(screen.getByText("make")).toBeInTheDocument();
    expect(screen.getByText(/aborted/)).toBeInTheDocument();
  });

  it("history_follows_the_newest_command_until_scrolled_up", () => {
    const row = (id: string, pane = "p1"): Block => (
      { id, pane, command: `run ${id}`, exit: 0, durationMs: 1, via: "client", principal: "native", state: "finished" });
    const source = createMockSource();
    const view = (blocks: Block[], pane = "p1") => <HistoryDrawer source={source} pane={pane} blocks={blocks} />;
    const { container, rerender } = render(view([row("1")]));
    const list = container.querySelector(".history-rows")!;
    let height = 200;
    Object.defineProperties(list, { clientHeight: { value: 100 }, scrollHeight: { get: () => height } });
    rerender(view([row("1"), row("2")]));
    expect(list.scrollTop).toBe(200);
    list.scrollTop = 20;
    fireEvent.scroll(list);
    height = 220;
    rerender(view([row("1"), row("2"), row("3")]));
    expect(list.scrollTop).toBe(20);
    list.scrollTop = 120;
    fireEvent.scroll(list);
    height = 240;
    rerender(view([row("1"), row("2"), row("3"), row("4")]));
    expect(list.scrollTop).toBe(240);
    list.scrollTop = 0;
    fireEvent.scroll(list);
    rerender(view([row("5", "p2")], "p2"));
    expect(list.scrollTop).toBe(240);
  });

  it("principal_that_repeats_via_is_shown_once", () => {
    const blocks: Block[] = [
      { id: "1", pane: "p1", command: "make", exit: 0, durationMs: null, via: "api", principal: "api", state: "finished" },
      { id: "2", pane: "p1", command: "ls", exit: 0, durationMs: null, via: "client", principal: "native", state: "finished" },
    ];
    render(<HistoryDrawer source={createMockSource()} pane="p1" blocks={blocks} />);
    expect(screen.getByText("exit 0 · api")).toBeInTheDocument();
    expect(screen.getByText("exit 0 · client · native")).toBeInTheDocument();
  });

  it("refused_attach_is_shown_once", async () => {
    const source = staticSource({
      status: {
        lease: null,
        server: "refused",
        message: "views cannot attach from inside a ptyra pane. Run this from another terminal",
      },
      tree: [],
      asks: [],
      blocks: [],
      agents: [],
    });
    render(<App source={source} panels={{ navigator: true, history: true }} />);
    expect(screen.getByTestId("attach-refused")).toHaveTextContent(
      "views cannot attach from inside a ptyra pane. Run this from another terminal",
    );
    source.emit({
      status: {
        lease: null,
        server: "refused",
        message: "views cannot attach from inside a ptyra pane. Run this from another terminal",
      },
    });
    await waitFor(() => {
      expect(screen.getAllByTestId("attach-refused")).toHaveLength(1);
    });
    expect(source.showCalls).toBe(0);
  });

  it("server_down_offers_restart", async () => {
    const user = userEvent.setup();
    const source = spySource(
      staticSource({
        status: { lease: null, server: "down", message: "server closed" },
        tree: [],
        asks: [],
        blocks: [],
        agents: [],
      }),
    );
    render(<App source={source} panels={{ navigator: true, history: true }} />);
    expect(screen.getByTestId("server-down")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Restart server" }));
    expect(source.calls.restart).toBe(1);
  });
});

describe("layout chrome", () => {
  it("shows_needs_you_history_search_and_status", () => {
    render(<App source={createMockSource()} panels={{ navigator: true, history: true }} />);
    expect(screen.getByText("Needs you")).toBeVisible();
    expect(screen.getByPlaceholderText("Search history")).toBeVisible();
    expect(screen.getByTestId("status-line")).toHaveTextContent("server running");
    expect(screen.getByTitle("New tab")).toBeVisible();
  });

  it("hides_tabs_with_no_panes", () => {
    const source = staticSource({
      shown: "p1",
      tree: [
        {
          workspace: "main",
          tabs: [
            { id: "tab-live", title: "shell", panes: [{ id: "p1" }] },
            { id: "tab-empty", title: "gone", panes: [] },
          ],
        },
      ],
      asks: [],
      blocks: [],
      agents: [],
    });
    render(<App source={source} panels={{ navigator: true, history: false }} />);
    expect(screen.getByTestId("tab-tab-live")).toBeVisible();
    expect(screen.queryByTestId("tab-tab-empty")).toBeNull();
    expect(screen.getByTestId("navigator")).toHaveTextContent("shell");
    expect(screen.getByTestId("navigator")).not.toHaveTextContent("gone");
  });

  it("history_skips_the_prompt_being_typed", () => {
    const block = (id: string, command: string, state: string): Block => ({
      id,
      pane: "p1",
      command,
      exit: state === "finished" ? 0 : null,
      durationMs: null,
      via: "input",
      principal: "",
      state,
    });
    const source = staticSource({
      shown: "p1",
      blocks: [block("1", "echo done", "finished"), block("2", "", "input")],
    });
    render(<App source={source} panels={{ navigator: false, history: true }} />);
    expect(screen.getByText("echo done")).toBeVisible();
    expect(document.querySelectorAll(".drawer .row")).toHaveLength(1);
  });

  it("history_renders_control_characters_as_caret_notation", () => {
    const source = staticSource({
      shown: "p1",
      blocks: [
        {
          id: "1",
          pane: "p1",
          command: "echo \x05\x03\x0f\x7f",
          exit: 0,
          durationMs: null,
          via: "keyboard",
          principal: "",
          state: "finished",
        },
      ],
    });
    render(<App source={source} panels={{ navigator: false, history: true }} />);
    expect(screen.getByText("echo ^E^C^O^?")).toBeVisible();
  });
});

it("previews, cancels, saves and resets border colors", async () => {
  const user = userEvent.setup();
  const source = createMockSource();
  let saved: import("../source.ts").Borders | undefined;
  source.borders = async (colors) => (saved = colors ?? saved) ?? [];
  const { container } = render(<App source={source} />);
  const click = (name: string) => user.click(screen.getByRole("button", { name }));
  const app = container.querySelector<HTMLElement>(".app")!;
  await click("Settings");
  await click("New profile");
  expect(screen.getByLabelText("Pane 1 Free")).toHaveValue("#24db86");
  await user.keyboard("{Escape}");
  await click("Settings");
  expect(screen.getByLabelText("Profile")).toHaveValue("0");
  await click("New profile");
  fireEvent.change(screen.getByLabelText("History"), { target: { value: "#ffdf36" } });
  fireEvent.change(screen.getByLabelText("Pane 3 Busy"), { target: { value: "#ff5263" } });
  await click("Save");
  expect(saved?.profiles[1].colors[9]).toBe("#ff5263");
  expect(app.style.getPropertyValue("--border-5")).toBe("#ffdf36");
  await click("Settings");
  await click("Reset defaults");
  await click("Save");
  expect(saved?.profiles[1].colors).toEqual(saved?.profiles[0].colors);
});

it("panel toggles follow the layout positions", async () => {
  const user = userEvent.setup();
  const source = createMockSource();
  source.borders = async (colors) => colors ?? {
    active: 0,
    layout: ["Chat", "Navigator", "History"],
    profiles: [{ name: "Default", colors: Array(18).fill("#24db86") }],
  };
  render(<App source={source} panels={{ navigator: true, history: true }} />);
  expect(await screen.findByLabelText("Chat")).toBeVisible();
  expect(screen.getByTestId("navigator")).toBeVisible();
  await user.click(screen.getByTitle("Show or hide the left panel"));
  expect(screen.getByLabelText("Chat")).not.toBeVisible();
  expect(screen.getByTestId("navigator")).toBeVisible();
  await user.click(screen.getByTitle("Show or hide the right panel"));
  expect(screen.queryByTestId("navigator")).toBeNull();
});

it("renames workspaces, tabs and panes without typing into the shell", async () => {
  const user = userEvent.setup();
  const source = spySource();
  const renamed: string[][] = [];
  source.rename = async (...args) => { renamed.push(args); };
  render(<App source={source} />);
  await user.click(await screen.findByTitle("Rename workspace main"));
  await user.keyboard("Projects{Enter}");
  await user.dblClick(await screen.findByTestId("tab-tab-1"));
  await user.keyboard("Backend{Enter}");
  await user.click(screen.getByRole("button", { name: "Rename pane pane-1" }));
  await user.keyboard("Logs{Enter}");
  expect(renamed).toEqual([["workspace", "main", "Projects"], ["tab", "tab-1", "Backend"], ["pane", "pane-1", "Logs"]]);
  expect(source.calls.sendKeys).toEqual([]);
});

it("opens the phone navigator as a drawer and pastes keyboard text", async () => {
  const width = window.innerWidth;
  try {
    Object.defineProperty(window, "innerWidth", { configurable: true, value: 390 });
    const source = spySource();
    render(<App source={source} />);
    await screen.findByTestId("pane-input");
    expect(screen.queryByTestId("navigator")).toBeNull();
    fireEvent.click(screen.getByTitle("Navigator"));
    const drawer = screen.getByTestId("navigator");
    fireEvent.click(drawer.querySelector(".pane")!);
    expect(screen.queryByTestId("navigator")).toBeNull();
    fireEvent.input(screen.getByTestId("pane-input"), { target: { value: "echo hello" } });
    expect(source.calls.paste).toEqual(["echo hello"]);
    const input = screen.getByTestId("pane-input") as HTMLTextAreaElement;
    expect(input.value).toBe("\u200b");
    for (const inputType of ["deleteContentBackward", "insertLineBreak"]) {
      const event = new InputEvent("beforeinput", { inputType, cancelable: true });
      fireEvent(input, event);
      expect(event.defaultPrevented).toBe(true);
    }
    fireEvent.click(screen.getByLabelText("Interrupt (Ctrl+C)"));
    fireEvent.input(input, { inputType: "insertParagraph" });
    fireEvent.click(screen.getByLabelText("Return"));
    expect(source.calls.sendKeys).toEqual(["\x7f", "\r", "\x03", "\r", "\r"]);
  } finally {
    Object.defineProperty(window, "innerWidth", { configurable: true, value: width });
  }
});
