import { cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createMockSource, type MockInit } from "../mock-source.ts";
import type { Notification, PtyraSource } from "../source.ts";
import { App } from "./App.tsx";

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

type SwitcherMock = PtyraSource & {
  calls: {
    sendKeys: { pane: string; keys: string }[];
    paste: { pane: string; text: string }[];
    answer: { pane: string; id: string; choice: string }[];
  };
  emitNotification: (n: Notification) => void;
  emitMenu: (id: string) => void;
  closePane: (pane: string) => Promise<void>;
};

function spy(base: PtyraSource): SwitcherMock {
  const menuListeners = new Set<(id: string) => void>();
  const calls = {
    sendKeys: [] as { pane: string; keys: string }[],
    paste: [] as { pane: string; text: string }[],
    answer: [] as { pane: string; id: string; choice: string }[],
  };
  const source = base as SwitcherMock;
  return {
    ...source,
    calls,
    emitMenu(id) {
      for (const listener of menuListeners) {
        listener(id);
      }
    },
    onMenu(listener) {
      menuListeners.add(listener);
      return () => {
        menuListeners.delete(listener);
      };
    },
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
  };
}

function fourPanes(init: MockInit = {}): SwitcherMock {
  return spy(
    createMockSource({
      shown: "p1",
      asks: [],
      blocks: [],
      panes: [
        { id: "p1", cwd: "/tmp", occupant: "builder", state: "unknown", lines: ["p1-screen"] },
        {
          id: "p2",
          cwd: "/tmp",
          agent: { name: "claude", state: "blocked" },
          lines: ["p2-screen"],
        },
        { id: "p3", cwd: "/tmp", occupant: "codex", state: "unknown", lines: ["p3-screen"] },
        { id: "p4", cwd: "/tmp", occupant: "helper", state: "unknown", lines: ["p4-screen"] },
      ],
      tabs: [
        { id: "tab-1", title: "one", tiles: { dir: "right", groups: [["p1"]] }, panes: ["p1"] },
        { id: "tab-2", title: "two", panes: ["p2"] },
        { id: "tab-3", title: "three", panes: ["p3"] },
        { id: "tab-4", title: "four", panes: ["p4"] },
      ],
      ...init,
    }),
  );
}

function stubFocus(active: boolean) {
  vi.spyOn(document, "hasFocus").mockReturnValue(active);
  window.dispatchEvent(new Event(active ? "focus" : "blur"));
}

async function openWithCmdP(user: ReturnType<typeof userEvent.setup>) {
  await user.keyboard("{Meta>}p{/Meta}");
}

function rowIds(section: HTMLElement): string[] {
  return [...section.querySelectorAll("[data-testid^='switcher-row-']")].map((row) =>
    row.getAttribute("data-testid")!.replace("switcher-row-", ""),
  );
}

describe("web quick switcher", () => {
  it("switcher_lists_what_needs_you_first", async () => {
    const user = userEvent.setup();
    stubFocus(true);
    const source = fourPanes({
      asks: [{ id: "ask-3", pane: "p3", occupant: "codex", prompt: "Ship it?", choices: ["Yes"] }],
    });
    render(<App source={source} panels={{ navigator: true, history: false }} />);
    await waitFor(() => expect(screen.getByTestId("tile-p1")).toBeVisible());

    source.emitNotification({
      kind: "failed",
      pane: "p4",
      block: "b4",
      command: "false",
      exit: 1,
    });

    await openWithCmdP(user);
    const switcher = await screen.findByTestId("switcher");
    expect(switcher).toBeVisible();

    const needs = within(switcher).getByTestId("switcher-needs");
    await waitFor(() => expect(rowIds(needs)).toEqual(["p3", "p2", "p4"]));
    expect(within(needs).getByTestId("switcher-row-p3")).toHaveTextContent("Ship it?");
    expect(within(needs).getByTestId("switcher-row-p2")).toHaveTextContent("blocked");
    expect(within(needs).getByTestId("switcher-row-p4")).toHaveTextContent("false exited 1");

    const panes = within(switcher).getByTestId("switcher-panes");
    expect(rowIds(panes)).toEqual(["p1"]);
    expect(within(panes).queryByTestId("switcher-row-p3")).toBeNull();
    expect(within(panes).queryByTestId("switcher-row-p2")).toBeNull();
    expect(within(panes).queryByTestId("switcher-row-p4")).toBeNull();
  });

  it("switcher_dot_matches_the_navigator_dot", async () => {
    const user = userEvent.setup();
    stubFocus(true);
    const source = fourPanes({
      asks: [{ id: "ask-3", pane: "p3", occupant: "codex", prompt: "Ship it?", choices: ["Yes"] }],
    });
    const { container } = render(<App source={source} panels={{ navigator: true, history: false }} />);
    await waitFor(() => expect(screen.getByTestId("tile-p1")).toBeVisible());
    const navigatorDot = await waitFor(() => {
      const ask = [...container.querySelectorAll("button.needs")].find((b) => b.textContent?.includes("Ask"));
      expect(ask).toBeTruthy();
      return ask!.querySelector<HTMLElement>(".dot")!;
    });

    await openWithCmdP(user);
    const row = within(await screen.findByTestId("switcher")).getByTestId("switcher-row-p3");
    const switcherDot = row.querySelector<HTMLElement>(".dot")!;
    expect(navigatorDot.style.backgroundColor).not.toBe("");
    expect(switcherDot.style.backgroundColor).toBe(navigatorDot.style.backgroundColor);
  });

  it("switcher_filters_by_every_word", async () => {
    const user = userEvent.setup();
    stubFocus(true);
    const source = spy(
      createMockSource({
        shown: "p1",
        asks: [],
        blocks: [],
        panes: [
          { id: "p1", cwd: "/tmp/web", occupant: "builder", lines: ["p1"] },
          { id: "p2", cwd: "/home/api", occupant: "reviewer", lines: ["p2"] },
          { id: "p3", cwd: "/tmp/api", occupant: "builder", lines: ["p3"] },
          { id: "p4", cwd: "/tmp", occupant: "reviewer", lines: ["p4"] },
        ],
        tabs: [
          { id: "tab-1", title: "one", panes: ["p1", "p2"] },
          { id: "tab-2", title: "two", panes: ["p3", "p4"] },
        ],
      }),
    );
    render(<App source={source} panels={{ navigator: true, history: false }} />);
    await waitFor(() => expect(screen.getByTestId("tile-p1")).toBeVisible());

    await openWithCmdP(user);
    const input = await screen.findByTestId("switcher-input");
    await user.type(input, "REV api");

    const switcher = screen.getByTestId("switcher");
    expect(within(switcher).getByTestId("switcher-row-p2")).toBeVisible();
    expect(within(switcher).queryByTestId("switcher-row-p1")).toBeNull();
    expect(within(switcher).queryByTestId("switcher-row-p3")).toBeNull();
    expect(within(switcher).queryByTestId("switcher-row-p4")).toBeNull();

    await user.clear(input);
    await user.type(input, "zzz");
    expect(within(switcher).getByText("No panes match")).toBeVisible();
    expect(within(switcher).queryByTestId("switcher-row-p2")).toBeNull();
    await user.keyboard("{Enter}");
    expect(screen.getByTestId("switcher")).toBeVisible();
    expect(screen.getByTestId("tile-p1")).toBeVisible();
  });

  it("switcher_shows_the_chosen_pane", async () => {
    const user = userEvent.setup();
    stubFocus(true);
    const source = spy(
      createMockSource({
        shown: "p1",
        asks: [],
        blocks: [],
        panes: [
          { id: "p1", cwd: "/tmp", occupant: "builder", lines: ["p1"] },
          { id: "p2", cwd: "/tmp", occupant: "reviewer", lines: ["p2"] },
          { id: "p5", cwd: "/tmp", occupant: "extra", lines: ["p5"] },
        ],
        tabs: [
          {
            id: "tab-1",
            title: "one",
            tiles: { dir: "right", groups: [["p1"]] },
            panes: ["p1", "p5"],
          },
          { id: "tab-2", title: "two", panes: ["p2"] },
        ],
      }),
    );
    render(<App source={source} panels={{ navigator: true, history: false }} />);
    await waitFor(() => expect(screen.getByTestId("tile-p1")).toBeVisible());

    await openWithCmdP(user);
    await screen.findByTestId("switcher");
    await user.click(screen.getByTestId("switcher-row-p5"));
    await waitFor(() => expect(screen.queryByTestId("switcher")).toBeNull());
    expect(screen.getByTestId("tile-p5")).toBeVisible();
    expect(screen.getByTestId("tile-p5").className).toMatch(/\bon\b/);

    await openWithCmdP(user);
    await screen.findByTestId("switcher");
    await user.keyboard("{ArrowDown}{ArrowDown}{Enter}");
    await waitFor(() => expect(screen.queryByTestId("switcher")).toBeNull());
    expect(screen.getByTestId("tab-tab-2").className).toMatch(/\bon\b/);
    expect(screen.getByTestId("tile-p2")).toBeVisible();
    expect(screen.getByTestId("tile-p2").className).toMatch(/\bon\b/);
  });

  it("switcher_escape_closes_and_keeps_focus", async () => {
    const user = userEvent.setup();
    stubFocus(true);
    const source = fourPanes();
    render(<App source={source} panels={{ navigator: false, history: false }} />);
    await waitFor(() => expect(screen.getByTestId("tile-p1")).toBeVisible());
    screen.getByTestId("pane-input").focus();

    await openWithCmdP(user);
    await screen.findByTestId("switcher");
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByTestId("switcher")).toBeNull());

    await user.keyboard("x");
    expect(source.calls.sendKeys).toEqual([{ pane: "p1", keys: "x" }]);
  });

  it("switcher_keys_never_reach_a_pane", async () => {
    const user = userEvent.setup();
    stubFocus(true);
    const source = fourPanes({
      asks: [{ id: "ask-3", pane: "p3", occupant: "codex", prompt: "Ship it?", choices: ["Yes"] }],
    });
    render(<App source={source} panels={{ navigator: false, history: false }} />);
    await waitFor(() => expect(screen.getByTestId("tile-p1")).toBeVisible());
    screen.getByTestId("pane-input").focus();

    await openWithCmdP(user);
    const input = await screen.findByTestId("switcher-input");
    await user.type(input, "abc");
    await user.keyboard("{Backspace}{ArrowDown}{ArrowUp}");
    await user.clear(input);
    await user.type(input, "zzz");
    await user.keyboard("{Enter}");

    expect(source.calls.sendKeys).toEqual([]);
    expect(source.calls.paste).toEqual([]);
    expect(source.calls.answer).toEqual([]);
    expect(screen.getByTestId("switcher")).toBeVisible();
  });

  it("one_cmd_p_press_opens_and_stays_open", async () => {
    const user = userEvent.setup();
    stubFocus(true);
    const source = fourPanes();
    render(<App source={source} panels={{ navigator: true, history: false }} />);
    await waitFor(() => expect(screen.getByTestId("tile-p1")).toBeVisible());

    await openWithCmdP(user);
    expect(await screen.findByTestId("switcher")).toBeVisible();
    expect(screen.getByTestId("switcher")).toBeVisible();
  });

  it("go_to_pane_menu_toggles_the_switcher", async () => {
    stubFocus(true);
    const source = fourPanes();
    render(<App source={source} panels={{ navigator: true, history: false }} />);
    await waitFor(() => expect(screen.getByTestId("tile-p1")).toBeVisible());

    source.emitMenu("go-to-pane");
    expect(await screen.findByTestId("switcher")).toBeVisible();
    source.emitMenu("go-to-pane");
    await waitFor(() => expect(screen.queryByTestId("switcher")).toBeNull());
  });

  it("pane_closed_while_open_drops_its_row", async () => {
    const user = userEvent.setup();
    stubFocus(true);
    const source = fourPanes();
    render(<App source={source} panels={{ navigator: true, history: false }} />);
    await waitFor(() => expect(screen.getByTestId("tile-p1")).toBeVisible());

    await openWithCmdP(user);
    await screen.findByTestId("switcher");
    expect(screen.getByTestId("switcher-row-p2")).toBeVisible();

    await user.keyboard("{ArrowDown}");
    await source.closePane("p2");
    await waitFor(() => expect(screen.queryByTestId("switcher-row-p2")).toBeNull());
    expect(screen.getByTestId("switcher")).toBeVisible();

    const rows = screen.getAllByTestId(/^switcher-row-/);
    expect(rows.length).toBeGreaterThan(0);
    const selected = rows.filter((row) => row.className.split(/\s+/).includes("on"));
    expect(selected).toHaveLength(1);
  });

  it("untitled_tab_shows_its_id", async () => {
    const user = userEvent.setup();
    stubFocus(true);
    const source = spy(
      createMockSource({
        shown: "p1",
        asks: [],
        blocks: [],
        panes: [
          { id: "p1", cwd: "/tmp", occupant: "builder", lines: ["p1"] },
          { id: "p2", cwd: "/tmp", occupant: "reviewer", lines: ["p2"] },
        ],
        tabs: [
          { id: "tab-1", title: "one", panes: ["p1"] },
          { id: "tab-bare", title: "", panes: ["p2"] },
        ],
      }),
    );
    render(<App source={source} panels={{ navigator: true, history: false }} />);
    await waitFor(() => expect(screen.getByTestId("tile-p1")).toBeVisible());

    await openWithCmdP(user);
    expect(await screen.findByTestId("switcher-row-p2")).toHaveTextContent("tab-bare");
  });
});
