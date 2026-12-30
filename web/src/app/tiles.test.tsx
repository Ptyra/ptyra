import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createMockSource, type MockInit } from "../mock-source.ts";
import type { PtyraSource } from "../source.ts";
import { App } from "./App.tsx";
import { agentCli, neighbor, SPLIT_FULL } from "./tiles.ts";

afterEach(() => {
  cleanup();
});

function tiled(init: MockInit = {}) {
  return createMockSource({
    shown: "p1",
    asks: [],
    blocks: [],
    panes: [
      { id: "p1", cwd: "/tmp", lines: ["p1-screen"] },
      { id: "p2", cwd: "/tmp", lines: ["p2-screen"] },
      { id: "p3", cwd: "/tmp", occupant: "builder", state: "unknown", lines: ["p3-screen"] },
    ],
    tiles: { dir: "right", groups: [["p1", "p3"], ["p2"]] },
    ...init,
  });
}

function spy(base: PtyraSource) {
  const calls = {
    sendKeys: [] as { pane: string; keys: string }[],
    paste: [] as { pane: string; text: string }[],
    answer: [] as { pane: string; id: string; choice: string }[],
    openTile: [] as string[],
    closeTile: [] as string[],
    split: [] as { pane: string; direction: string; ssh?: string }[],
    remember: [] as string[],
    closePane: [] as string[],
    zoom: [] as string[],
  };
  const source: PtyraSource & { calls: typeof calls } = {
    ...base,
    calls,
    async sendKeys(pane, keys) {
      calls.sendKeys.push({ pane, keys });
      await base.sendKeys(pane, keys);
    },
    async paste(pane, text) {
      calls.paste.push({ pane, text });
      await base.paste(pane, text);
    },
    async answer(pane, id, choice) {
      calls.answer.push({ pane, id, choice });
      await base.answer(pane, id, choice);
    },
    async openTile(pane) {
      calls.openTile.push(pane);
      await base.openTile(pane);
    },
    async closeTile(pane) {
      calls.closeTile.push(pane);
      await base.closeTile(pane);
    },
    async split(pane, direction, ssh) {
      calls.split.push({ pane, direction, ssh });
      return base.split(pane, direction, ssh);
    },
    async rememberDestination(dest) {
      calls.remember.push(dest);
      await base.rememberDestination(dest);
    },
    async closePane(pane) {
      calls.closePane.push(pane);
      await base.closePane(pane);
    },
    async zoom(pane) {
      calls.zoom.push(pane);
      await base.zoom(pane);
    },
  };
  return source;
}

/** The id of the tile whose header names this ssh destination. */
async function splitPaneShowing(dest: string): Promise<string> {
  const header = await screen.findByText(dest, { selector: ".tile-host" });
  const id = header.closest("[data-testid^='tile-header-']")?.getAttribute("data-testid");
  return id!.replace("tile-header-", "");
}

describe("tiled desktop UI", () => {
  it("tiles_render_each_pane", async () => {
    render(<App source={tiled()} panels={{ navigator: true, history: true }} />);
    await waitFor(() => expect(screen.getByTestId("tile-p1")).toBeVisible());
    expect(screen.getByTestId("tile-header-p1")).toHaveTextContent("p1");
    expect(screen.getByTestId("tile-header-p3")).toHaveTextContent("p3");
    expect(screen.getByTestId("tile-header-p2")).toHaveTextContent("p2");
    expect(screen.getByTestId("tile-p1")).toHaveAttribute("data-col", "0");
    expect(screen.getByTestId("tile-p1")).toHaveAttribute("data-row", "0");
    expect(screen.getByTestId("tile-p3")).toHaveAttribute("data-col", "0");
    expect(screen.getByTestId("tile-p3")).toHaveAttribute("data-row", "1");
    expect(screen.getByTestId("tile-p2")).toHaveAttribute("data-col", "1");
    expect(screen.getByTestId("tile-p2")).toHaveAttribute("data-row", "0");
    expect(screen.getByTestId("pane-canvas-p1")).toBeInTheDocument();
    expect(screen.getByTestId("pane-canvas-p3")).toBeInTheDocument();
    expect(screen.getByTestId("pane-canvas-p2")).toBeInTheDocument();
  });

  it("keys_go_only_to_the_focused_tile", async () => {
    const user = userEvent.setup();
    const source = spy(tiled());
    render(<App source={source} panels={{ navigator: false, history: false }} />);
    await user.click(screen.getByTestId("tile-p3"));
    const input = screen.getByTestId("pane-input");
    input.focus();
    await user.keyboard("x");
    expect(source.calls.sendKeys).toEqual([{ pane: "p3", keys: "x" }]);
  });

  it("clicking_a_tile_sends_nothing", async () => {
    const user = userEvent.setup();
    const source = spy(tiled());
    render(<App source={source} panels={{ navigator: false, history: false }} />);
    await user.click(screen.getByTestId("tile-p2"));
    expect(screen.getByTestId("tile-p2").className).toMatch(/\bon\b/);
    expect(source.calls.sendKeys).toEqual([]);
    expect(source.calls.paste).toEqual([]);
  });

  it("keys_follow_focus_at_keypress", async () => {
    const user = userEvent.setup();
    const source = spy(tiled());
    render(<App source={source} panels={{ navigator: false, history: false }} />);
    await waitFor(() => expect(screen.getByTestId("tile-p1")).toBeVisible());
    screen.getByTestId("pane-input").focus();
    await user.keyboard("a");
    await user.click(screen.getByTestId("tile-p2"));
    screen.getByTestId("pane-input").focus();
    await user.keyboard("b");
    expect(source.calls.sendKeys).toEqual([
      { pane: "p1", keys: "a" },
      { pane: "p2", keys: "b" },
    ]);
  });

  it("ask_banner_over_its_tile_only", async () => {
    const user = userEvent.setup();
    const source = spy(
      tiled({
        asks: [{ id: "ask-2", pane: "p2", prompt: "Ship it?", choices: ["Yes", "No"] }],
      }),
    );
    render(<App source={source} panels={{ navigator: false, history: false }} />);
    const tile = screen.getByTestId("tile-p2");
    expect(within(tile).getByTestId("ask-banner")).toHaveTextContent("Ship it?");
    expect(within(screen.getByTestId("tile-p1")).queryByTestId("ask-banner")).toBeNull();
    expect(within(screen.getByTestId("tile-p3")).queryByTestId("ask-banner")).toBeNull();
    await user.click(within(tile).getByRole("button", { name: "Yes" }));
    expect(source.calls.answer).toEqual([{ pane: "p2", id: "ask-2", choice: "Yes" }]);
    await user.click(screen.getByTestId("pane-canvas-p2"));
    expect(source.calls.answer).toEqual([{ pane: "p2", id: "ask-2", choice: "Yes" }]);
  });

  it("split_buttons_and_menu_disable_when_full", async () => {
    const { rerender } = render(
      <App
        source={tiled({
          panes: [
            { id: "p1" },
            { id: "p2" },
            { id: "p3" },
            { id: "p4" },
          ],
          tiles: { dir: "right", groups: [["p1", "p3"], ["p2", "p4"]] },
        })}
        panels={{ navigator: false, history: false }}
      />,
    );
    for (const id of ["p1", "p2", "p3", "p4"]) {
      const header = screen.getByTestId(`tile-header-${id}`);
      expect(within(header).getAllByTitle(SPLIT_FULL)).toHaveLength(2);
      for (const button of within(header).getAllByTitle(SPLIT_FULL)) {
        expect(button).toBeDisabled();
      }
    }
    rerender(
      <App
        source={tiled({
          panes: [{ id: "p1" }, { id: "p2" }],
          tiles: { dir: "right", groups: [["p1"], ["p2"]] },
        })}
        panels={{ navigator: false, history: false }}
      />,
    );
    const header = screen.getByTestId("tile-header-p1");
    expect(within(header).getByRole("button", { name: "Split right" })).toBeDisabled();
    expect(within(header).getByRole("button", { name: "Split right" })).toHaveAttribute("title", SPLIT_FULL);
    expect(within(header).getByRole("button", { name: "Split down" })).toBeEnabled();
  });

  it("split_on_another_machine_runs_ssh", async () => {
    const user = userEvent.setup();
    const base = tiled({
      panes: [{ id: "p1" }],
      tiles: { dir: "right", groups: [["p1"]] },
      destinations: ["old-box"],
    });
    const source = spy(base);
    render(<App source={source} panels={{ navigator: false, history: false }} />);
    await user.click(within(screen.getByTestId("tile-header-p1")).getByRole("button", { name: "Split down" }));
    expect(screen.getByTestId("split-dialog")).toBeVisible();
    await user.click(screen.getByLabelText("Another machine"));
    expect(screen.getByRole("button", { name: "old-box" })).toBeVisible();
    await user.clear(screen.getByTestId("ssh-destination"));
    await user.type(screen.getByTestId("ssh-destination"), "mac-mini");
    await user.click(screen.getByRole("button", { name: "Split" }));
    await waitFor(() => expect(source.calls.split).toEqual([{ pane: "p1", direction: "below", ssh: "mac-mini" }]));
    const pane = await splitPaneShowing("mac-mini");
    // Remembered only once a shell on that machine reports in, so a typo is not kept.
    expect(source.calls.remember).toEqual([]);
    base.locate(pane, "mac-mini.tail");
    await waitFor(() => expect(source.calls.remember).toEqual(["mac-mini"]));
  });

  it("ssh_that_ends_before_a_shell_is_noticed_and_not_remembered", async () => {
    const user = userEvent.setup();
    const base = tiled({ panes: [{ id: "p1" }], tiles: { dir: "right", groups: [["p1"]] } });
    const source = spy(base);
    render(<App source={source} panels={{ navigator: false, history: false }} />);
    await user.click(within(screen.getByTestId("tile-header-p1")).getByRole("button", { name: "Split down" }));
    await user.click(screen.getByLabelText("Another machine"));
    await user.type(screen.getByTestId("ssh-destination"), "typo-box");
    await user.click(screen.getByRole("button", { name: "Split" }));
    const pane = await splitPaneShowing("typo-box");
    await base.closePane(pane);
    await waitFor(() =>
      expect(screen.getByTestId("status-line")).toHaveTextContent(
        "ssh typo-box ended before a shell started",
      ),
    );
    expect(source.calls.remember).toEqual([]);
  });

  it("split_dialog_holds_the_keyboard", async () => {
    const user = userEvent.setup();
    const source = spy(tiled({ panes: [{ id: "p1" }], tiles: { dir: "right", groups: [["p1"]] } }));
    render(<App source={source} panels={{ navigator: false, history: false }} />);
    const input = await screen.findByTestId("pane-input");
    input.focus();
    await user.keyboard("{Meta>}{Shift>}d{/Shift}{/Meta}");
    expect(screen.getByTestId("split-dialog")).toBeVisible();
    await user.keyboard("{Escape}");
    expect(screen.queryByTestId("split-dialog")).toBeNull();
    expect(document.activeElement).toBe(input);
    await user.keyboard("{Meta>}{Shift>}d{/Shift}{/Meta}");
    await user.keyboard("{Enter}");
    await waitFor(() => expect(source.calls.split).toEqual([{ pane: "p1", direction: "below" }]));
    expect(source.calls.sendKeys).toEqual([]);
  });

  it("close_confirm_holds_the_keyboard_and_enter_keeps_the_pane", async () => {
    const user = userEvent.setup();
    const source = spy(
      tiled({
        blocks: [
          {
            id: "b-run",
            pane: "p1",
            command: "sleep 9",
            exit: null,
            durationMs: null,
            via: "keyboard",
            principal: "",
            state: "running",
          },
        ],
      }),
    );
    render(<App source={source} panels={{ navigator: false, history: false }} />);
    await user.click(within(screen.getByTestId("tile-header-p1")).getByRole("button", { name: "Close" }));
    expect(screen.getByTestId("close-confirm")).toBeVisible();
    await user.keyboard("{Enter}");
    expect(screen.queryByTestId("close-confirm")).toBeNull();
    expect(source.calls.closePane).toEqual([]);
    expect(source.calls.sendKeys).toEqual([]);
  });

  it("failed_ssh_destination_is_not_remembered", async () => {
    const user = userEvent.setup();
    const source = spy(
      tiled({
        panes: [{ id: "p1" }],
        tiles: { dir: "right", groups: [["p1"]] },
        splitError: "ssh failed",
      }),
    );
    render(<App source={source} panels={{ navigator: false, history: false }} />);
    await user.click(within(screen.getByTestId("tile-header-p1")).getByRole("button", { name: "Split down" }));
    await user.click(screen.getByLabelText("Another machine"));
    await user.type(screen.getByTestId("ssh-destination"), "missing-host");
    await user.click(screen.getByRole("button", { name: "Split" }));
    await waitFor(() => expect(screen.getByTestId("split-error")).toHaveTextContent("ssh failed"));
    expect(source.calls.remember).toEqual([]);
  });

  it("closed_tile_moves_focus_and_drops_its_session", async () => {
    const user = userEvent.setup();
    const base = tiled();
    const source = spy(base);
    render(<App source={source} panels={{ navigator: false, history: false }} />);
    await user.click(screen.getByTestId("tile-p3"));
    await base.closePane("p3");
    await waitFor(() => expect(source.calls.closeTile).toContain("p3"));
    await waitFor(() => expect(screen.queryByTestId("tile-p3")).toBeNull());
    screen.getByTestId("pane-input").focus();
    await user.keyboard("z");
    expect(source.calls.sendKeys.at(-1)).toEqual({ pane: "p1", keys: "z" });
  });

  it("close_asks_when_a_block_is_running", async () => {
    const user = userEvent.setup();
    const source = spy(
      tiled({
        blocks: [
          {
            id: "b-run",
            pane: "p1",
            command: "sleep 9",
            exit: null,
            durationMs: null,
            via: "keyboard",
            principal: "",
            state: "running",
          },
        ],
      }),
    );
    render(<App source={source} panels={{ navigator: false, history: false }} />);
    await user.click(within(screen.getByTestId("tile-header-p1")).getByRole("button", { name: "Close" }));
    expect(screen.getByTestId("close-confirm")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(source.calls.closePane).toEqual([]);
  });

  it("zoom_shows_one_tile", async () => {
    const user = userEvent.setup();
    render(<App source={tiled()} panels={{ navigator: false, history: false }} />);
    await user.click(within(screen.getByTestId("tile-header-p1")).getByRole("button", { name: "Zoom" }));
    await waitFor(() => expect(screen.queryByTestId("tile-p2")).toBeNull());
    expect(screen.getByTestId("tile-p1")).toBeVisible();
    await user.click(within(screen.getByTestId("tile-header-p1")).getByRole("button", { name: "Unzoom" }));
    await waitFor(() => expect(screen.getByTestId("tile-p2")).toBeVisible());
  });

  it("a_split_while_zoomed_zooms_the_new_pane", async () => {
    const user = userEvent.setup();
    const source = spy(createMockSource({ asks: [], panes: [{ id: "p1", cwd: "/tmp", lines: ["p1"] }], tiles: { dir: "right", groups: [["p1"]] } }));
    render(<App source={source} panels={{ navigator: true, history: true }} />);
    await user.click(within(screen.getByTestId("tile-header-p1")).getByRole("button", { name: "Zoom" }));
    await user.click(await within(screen.getByTestId("tile-header-p1")).findByRole("button", { name: "Split right" }));
    await user.click(screen.getByRole("button", { name: "Split" }));
    await waitFor(() => expect(screen.queryByTestId("tile-p1")).toBeNull());
    const made = source.calls.zoom.at(-1)!;
    expect(source.calls.zoom).toEqual(["p1", made]);
    expect(screen.getByTestId("tile-" + made)).toBeVisible();
    expect(screen.getByTestId("history")).toHaveTextContent("History · " + made);
    await user.click(within(screen.getByTestId("tile-header-" + made)).getByRole("button", { name: "Unzoom" }));
    await waitFor(() => expect(screen.getByTestId("tile-p1")).toBeVisible());
  });

  it("selecting_a_pane_while_zoomed_zooms_that_pane", async () => {
    const user = userEvent.setup();
    const source = spy(tiled());
    render(<App source={source} panels={{ navigator: true, history: true }} />);
    await user.click(within(screen.getByTestId("tile-header-p1")).getByRole("button", { name: "Zoom" }));
    await waitFor(() => expect(screen.queryByTestId("tile-p2")).toBeNull());
    await user.click(screen.getByRole("button", { name: /p2/ }));
    await waitFor(() => expect(screen.getByTestId("tile-p2")).toBeVisible());
    expect(screen.queryByTestId("tile-p1")).toBeNull();
    expect(screen.queryByTestId("tile-p3")).toBeNull();
    expect(within(screen.getByTestId("tile-header-p2")).getByRole("button", { name: "Unzoom" })).toBeVisible();
    expect(screen.getByTestId("history")).toHaveTextContent("History · p2");
    expect(source.calls.zoom).toEqual(["p1", "p2"]);
    await user.click(within(screen.getByTestId("tile-header-p2")).getByRole("button", { name: "Unzoom" }));
    await waitFor(() => expect(screen.getByTestId("tile-p1")).toBeVisible());
    expect(screen.getByTestId("tile-p2")).toBeVisible();
    expect(screen.getByTestId("tile-p3")).toBeVisible();
  });

  it("history_follows_the_focused_tile", async () => {
    const user = userEvent.setup();
    render(
      <App
        source={tiled({
          blocks: [
            {
              id: "b2",
              pane: "p2",
              command: "make",
              exit: 0,
              durationMs: 1,
              via: "keyboard",
              principal: "",
              state: "finished",
            },
          ],
        })}
        panels={{ navigator: false, history: true }}
      />,
    );
    await user.click(screen.getByTestId("tile-p2"));
    expect(screen.getByTestId("history")).toHaveTextContent("History · p2");
  });

  it("history_keeps_each_tiles_blocks", async () => {
    // The desktop core sends each tile's blocks on its own, so a later tile's list must not
    // replace an earlier tile's.
    const user = userEvent.setup();
    const base = tiled();
    const block = (id: string, pane: string, command: string) => ({
      id,
      pane,
      command,
      exit: 0,
      durationMs: 1,
      via: "keyboard",
      principal: "",
      state: "finished",
    });
    const source: PtyraSource = {
      ...base,
      subscribe(listener) {
        const stop = base.subscribe((update) => listener({ ...update, blocks: undefined }));
        listener({ pane: "p1", shown: "p1", blocks: [block("b1", "p1", "echo left")] });
        listener({ pane: "p2", shown: "p2", blocks: [block("b2", "p2", "echo right")] });
        return stop;
      },
    };
    render(<App source={source} panels={{ navigator: false, history: true }} />);
    await user.click(screen.getByTestId("tile-p1"));
    expect(screen.getByTestId("history")).toHaveTextContent("echo left");
    await user.click(screen.getByTestId("tile-p2"));
    expect(screen.getByTestId("history")).toHaveTextContent("echo right");
  });

  it("pane_labels_show_after_the_state_in_the_header_and_navigator", async () => {
    render(
      <App
        source={tiled({
          panes: [
            {
              id: "p1",
              cwd: "/tmp",
              occupant: "builder",
              state: "unknown",
              labels: [{ extension: "hello", text: "hello", url: "https://ptyra.com" }],
              lines: ["p1-screen"],
            },
            { id: "p2", cwd: "/tmp", lines: ["p2-screen"] },
            { id: "p3", cwd: "/tmp", occupant: "builder", state: "unknown", lines: ["p3-screen"] },
          ],
        })}
        panels={{ navigator: true, history: false }}
      />,
    );
    expect(await screen.findAllByText("hello")).not.toHaveLength(0);
    expect(screen.getAllByRole("link", { name: "hello" })[0]).toHaveAttribute("href", "https://ptyra.com");
  });

  it("unknown_agent_in_tile_header_stays_unknown", async () => {
    render(<App source={tiled()} panels={{ navigator: false, history: false }} />);
    const mark = screen.getByTestId("tile-agent-p3");
    expect(mark).toHaveAttribute("data-state", "unknown");
    expect(mark).toHaveTextContent("unknown");
    expect(mark.className).not.toMatch(/\bidle\b/);
  });

  it("navigator_untiled_pane_shows_in_focused_tile", async () => {
    const user = userEvent.setup();
    const base = tiled({
      panes: [
        { id: "p1" },
        { id: "p2" },
        { id: "p3", occupant: "builder", state: "unknown" },
        { id: "p5", lines: ["untiled"] },
      ],
    });
    const source = spy(base);
    render(<App source={source} panels={{ navigator: true, history: false }} />);
    const before = JSON.stringify(base.tiles());
    await user.click(screen.getByRole("button", { name: /p5/ }));
    await waitFor(() => expect(source.calls.openTile).toContain("p5"));
    expect(JSON.stringify(base.tiles())).toBe(before);
    expect(screen.getByTestId("tile-p5")).toBeVisible();
  });

  it("tile_header_shows_reported_agent", async () => {
    render(
      <App
        source={tiled({
          panes: [
            { id: "p1", agent: { name: "claude", state: "working" } },
            { id: "p2" },
            { id: "p3" },
          ],
        })}
        panels={{ navigator: false, history: false }}
      />,
    );
    expect(screen.getByTestId("tile-agent-p1")).toHaveTextContent("claude working");
    expect(screen.getByTestId("tile-agent-p1")).toHaveAttribute("data-state", "working");
  });

  it("says_when_a_running_agent_does_not_report", async () => {
    const source = tiled({
      panes: [{ id: "p1" }, { id: "p2" }, { id: "p3" }],
      blocks: [
        { id: "b1", pane: "p1", command: "claude --continue", exit: null, durationMs: null, via: "human", principal: "", state: "running" },
        { id: "b2", pane: "p2", command: "sleep 9", exit: null, durationMs: null, via: "human", principal: "", state: "running" },
      ],
    });
    render(<App source={source} panels={{ navigator: false, history: false }} />);
    const note = await screen.findByText("claude: no status");
    expect(note).toHaveAttribute("href", "https://ptyra.com/docs/agents");
    expect(screen.getAllByText(/no status/)).toHaveLength(1);
    act(() => source.setAgent("p1", { name: "claude", state: "idle" }));
    expect(screen.queryByText(/no status/)).toBeNull();
    expect(screen.getByTestId("tile-agent-p1")).toHaveTextContent("claude idle");
    // Its question was answered and it has not reported since: busy, with no state to name.
    act(() => source.setAgent("p1", { name: "claude", state: "unknown" }));
    expect(screen.getByTestId("tile-agent-p1").textContent).toBe("claude");
  });

  it("a_running_agent_without_a_report_has_the_free_color", async () => {
    const [free, busy, done, attention] = ["#00aa01", "#00aa02", "#00aa03", "#00aa04"];
    const source = tiled({
      panes: [{ id: "p1" }, { id: "p2" }, { id: "p3" }],
      blocks: [
        { id: "b1", pane: "p1", command: "codex", exit: null, durationMs: null, via: "human", principal: "", state: "running" },
        { id: "b2", pane: "p2", command: "sleep 9", exit: null, durationMs: null, via: "human", principal: "", state: "running" },
      ],
    });
    source.borders = async (colors) => colors ?? {
      active: 0,
      profiles: [{ name: "Test", colors: [...Array(4).fill([free, busy, done, attention]).flat(), "#0000ff", "#ff8800"] }],
    };
    render(<App source={source} panels={{ navigator: false, history: false }} />);
    const accent = (pane: string) => screen.getByTestId(`tile-${pane}`).style.getPropertyValue("--accent");
    await waitFor(() => expect(accent("p2")).toBe(busy));
    expect(screen.getByText("codex: no status")).toBeVisible();
    expect(accent("p1")).toBe(free);
    act(() => source.setAgent("p1", { name: "codex", state: "working" }));
    expect(accent("p1")).toBe(busy);
    act(() => source.setAgent("p1", { name: "codex", state: "unknown" }));
    expect(accent("p1")).toBe(busy);
  });

  it("offers_commands_from_every_pane", async () => {
    const source = tiled({ panes: [{ id: "p1" }, { id: "p2" }, { id: "p3" }], blocks: [] });
    const read = vi.fn(async (pane: string) => [
      { id: pane === "p3" ? "3" : "1", pane, command: "make " + pane, exit: 0, durationMs: 1, via: "client", principal: "", state: "finished" },
    ]);
    source.searchBlocks = read;
    source.subscribe = ((next) => (listener) => next((u) => listener(u.screen ? { ...u, editor: "make", screen: { ...u.screen, cursor: { row: 0, col: 0, visible: true } } } : u)))(source.subscribe);
    render(<App source={source} panels={{ navigator: false, history: false }} />);
    await waitFor(() => expect(read).toHaveBeenCalledTimes(3));
    act(() => source.setAgent("p1", null));
    await waitFor(() => expect(within(screen.getByRole("listbox", { name: "Past commands" })).getAllByRole("option").map((row) => row.textContent)).toEqual(["make p3", "make p1", "make p2"]));
  });

  it("navigator_prefers_occupant_state", async () => {
    render(
      <App
        source={tiled({
          panes: [
            {
              id: "p1",
              occupant: "builder",
              state: "blocked",
              agent: { name: "claude", state: "working" },
            },
            { id: "p2" },
            { id: "p3" },
          ],
        })}
        panels={{ navigator: true, history: false }}
      />,
    );
    const mark = screen.getByTestId("agent-state-builder");
    expect(mark).toHaveAttribute("data-state", "blocked");
    expect(mark).toHaveTextContent("blocked");
    expect(screen.queryByTestId("agent-state-claude")).toBeNull();
  });

  it("needs_you_lists_a_blocked_reported_agent", async () => {
    render(
      <App
        source={tiled({
          panes: [
            { id: "p1", agent: { name: "claude", state: "blocked" } },
            { id: "p4", title: "infra", agent: { name: "grok", state: "blocked" } },
            { id: "p2", agent: { name: "codex", state: "working" } },
            {
              id: "p3",
              occupant: "builder",
              state: "blocked",
              agent: { name: "claude", state: "blocked" },
            },
          ],
        })}
        panels={{ navigator: true, history: false }}
      />,
    );
    const row = await screen.findByTestId("needs-p1");
    expect(row).toHaveTextContent(/^claude blocked$/);
    expect(screen.getByTestId("needs-p4")).toHaveTextContent(/^grok blocked · infra$/);
    expect(screen.queryByTestId("needs-p2")).toBeNull();
    expect(screen.queryByTestId("needs-p3")).toBeNull();
    expect(screen.queryByText("Nothing needs you")).toBeNull();
  });

  it("focus_moves_into_a_tile_that_spans_two_cells", () => {
    // p1 fills the left column; p2 over p3 on the right.
    const tiles = { dir: "right", groups: [["p1"], ["p2", "p3"]] };
    expect(neighbor(tiles, "p3", "left")).toBe("p1");
    expect(neighbor(tiles, "p2", "left")).toBe("p1");
    expect(neighbor(tiles, "p1", "right")).toBe("p2");
    expect(neighbor(tiles, "p3", "up")).toBe("p2");
    expect(neighbor(tiles, "p1", "up")).toBeUndefined();
    // Rows: p1 over p2 on top, p3 fills the bottom row.
    const rows = { dir: "below", groups: [["p1", "p2"], ["p3"]] };
    expect(neighbor(rows, "p2", "down")).toBe("p3");
    expect(neighbor(rows, "p3", "up")).toBe("p1");
  });
});

it("pane_borders_and_navigator_dots_follow_each_pane_state", async () => {
  const [free, busy, done, attention] = ["#00aa01", "#00aa02", "#00aa03", "#00aa04"];
  const rgb = (hex: string) => `rgb(${[1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16)).join(", ")})`;
  const blocks = [
    { id: "b2", pane: "p2", command: "sleep 9", exit: null, durationMs: null, via: "human", principal: "", state: "running" },
    { id: "b4", pane: "p4", command: "true", exit: null, durationMs: null, via: "human", principal: "", state: "running" },
  ];
  const source = createMockSource({
    shown: "p1",
    panes: ["p1", "p2", "p3", "p4"].map(id => ({ id, cwd: "/tmp" })),
    tiles: { dir: "right", groups: [["p1", "p3"], ["p2", "p4"]] },
    asks: [{ id: "a3", pane: "p3", prompt: "Allow?", choices: ["Yes"] }],
    blocks,
  });
  // Every position gets the same four state colors, so only the state decides.
  source.borders = async (colors) => colors ?? {
    active: 0,
    profiles: [{ name: "Test", colors: [...Array(4).fill([free, busy, done, attention]).flat(), "#0000ff", "#ff8800"] }],
  };
  render(<App source={source} panels={{ navigator: true, history: true }} />);
  const expectState = (pane: string, color: string) => {
    expect(screen.getByTestId(`tile-${pane}`).style.getPropertyValue("--accent")).toBe(color);
    const row = within(screen.getByTestId("navigator")).getByTitle(new RegExp(`^${pane} `));
    expect((row.querySelector(".dot") as HTMLElement).style.backgroundColor).toBe(rgb(color));
  };
  await waitFor(() => expectState("p3", attention));
  act(() => source.setAgent("p1", { name: "claude", state: "unknown" }));
  expectState("p1", free);
  expectState("p2", busy);
  expectState("p4", busy);

  // Its program is still running, but the agent says it has nothing to do.
  act(() => source.setAgent("p4", { name: "claude", state: "idle" }));
  expectState("p4", free);
  act(() => source.setAgent("p4", null));
  expectState("p4", busy);

  act(() => source.setAgent("p1", { name: "claude", state: "blocked" }));
  expectState("p1", attention);
  act(() => source.setAgent("p1", { name: "claude", state: "working" }));
  expectState("p1", busy);
  act(() => source.setAgent("p1", { name: "claude", state: "background" }));
  expectState("p1", busy);
  expect(screen.getByTestId("tile-agent-p1")).toHaveTextContent("claude background");
  expect(screen.getByTestId("agent-state-claude")).toHaveTextContent("background");
  act(() => source.setAgent("p1", { name: "claude", state: "done" }));
  expectState("p1", done);

  vi.useFakeTimers();
  try {
    Object.assign(blocks[1], { state: "finished", exit: 0, durationMs: 5 });
    act(() => source.setAgent("p4", null));
    expectState("p4", done);
    act(() => { vi.advanceTimersByTime(4000); });
    expectState("p4", free);
  } finally {
    vi.useRealTimers();
  }
});

it("names the agent CLI a command line starts", () => {
  expect(["claude", "cd x && FOO=1 /opt/bin/codex --yolo", "npx grok"].map(agentCli)).toEqual(["claude", "codex", "grok"]);
  expect(["vim claude", "echo codex", "", undefined].map(agentCli)).toEqual([undefined, undefined, undefined, undefined]);
});

it("adds a selection to the hidden Chat panel or to an agent on screen, without Enter", async () => {
  const user = userEvent.setup();
  const context = vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(((kind: string) => kind === "2d"
    ? new Proxy({}, { get: (_t, key) => key === "measureText" ? () => ({ width: 8 }) : () => {}, set: () => true })
    : null) as never);
  localStorage.setItem("ptyra.chat.hidden", "yes");
  try {
    const running = { id: "b1", pane: "p2", command: "claude", exit: null, durationMs: null, via: "client", principal: "me", state: "running" };
    const source = spy(tiled({ blocks: [running] }));
    render(<App source={source} />);
    const tile = await screen.findByTestId("tile-p1");
    const input = within(tile).getByRole("textbox", { name: "Terminal input" });
    const select = () => {
      fireEvent.mouseDown(input, { clientX: 0, clientY: 5 });
      fireEvent.mouseMove(window, { clientX: 16, clientY: 5 });
      fireEvent.mouseUp(window, { clientX: 16, clientY: 5 });
    };
    select();
    const names = within(screen.getByRole("toolbar", { name: "Selected text" })).getAllByRole("button").map(b => b.textContent);
    expect(names).toEqual(["Copy", "Add to Chat", "Add to claude · p2"]); // p3's occupant does not read its pane
    await user.click(screen.getByRole("button", { name: "Add to claude · p2" }));
    expect(source.calls.paste).toEqual([{ pane: "p2", text: "p1 " }]);
    expect(screen.getByTestId("tile-p2")).toHaveClass("on");

    select();
    expect(screen.getByLabelText("Message")).not.toBeVisible();
    await user.click(screen.getByRole("button", { name: "Add to Chat" }));
    expect(screen.getByLabelText("Message")).toBeVisible();
    expect(screen.getByLabelText("Message")).toHaveValue("```\np1\n```\n");
    expect(source.calls.paste).toHaveLength(1);
    expect(source.calls.sendKeys).toEqual([]);
  } finally {
    context.mockRestore();
    localStorage.removeItem("ptyra.chat.hidden");
  }
});
