import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createMockSource, type MockInit } from "../mock-source.ts";
import type { Notification, PtyraSource } from "../source.ts";
import { App } from "./App.tsx";

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

type NotifyCall = { title: string; body: string; pane: string };

type NotifyMock = PtyraSource & {
  calls: { bounce: number; badge: number[]; notify: NotifyCall[] };
  emitNotification: (n: Notification) => void;
  emitDockClick: () => void;
  emitWindowFocus: (active: boolean) => void;
  emitNotificationClick: (pane: string) => void;
  setAgent: (pane: string, agent: { name: string; state: string } | null) => void;
  closePane: (pane: string) => Promise<void>;
};

function twoTabs(init: MockInit = {}): NotifyMock {
  return createMockSource({
    shown: "p1",
    asks: [],
    blocks: [],
    panes: [
      { id: "p1", cwd: "/tmp", occupant: "builder", state: "unknown", lines: ["p1-screen"] },
      { id: "p2", cwd: "/tmp", occupant: "reviewer", state: "unknown", lines: ["p2-screen"] },
      { id: "p3", cwd: "/tmp", occupant: "claude", state: "unknown", lines: ["p3-screen"] },
    ],
    tabs: [
      { id: "tab-1", title: "one", tiles: { dir: "right", groups: [["p1"]] }, panes: ["p1"] },
      { id: "tab-2", title: "two", panes: ["p2"] },
      { id: "tab-3", title: "three", panes: ["p3"] },
    ],
    ...init,
  }) as NotifyMock;
}

function stubFocus(active: boolean) {
  vi.spyOn(document, "hasFocus").mockReturnValue(active);
  window.dispatchEvent(new Event(active ? "focus" : "blur"));
}

describe("web notification reactions", () => {
  it("keeps history out of alerts and clears a new failure when viewed", async () => {
    stubFocus(true);
    const source = twoTabs({ blocks: [{ id: "old", pane: "p1", command: "false", exit: 1,
      durationMs: 1, via: "human", principal: "local", state: "finished" }] });
    render(<App source={source} panels={{ navigator: true, history: false }} />);
    await screen.findByTestId("tile-p1");
    expect(screen.getByText("Nothing needs you")).toBeVisible();
    source.emitNotification({ kind: "failed", pane: "p2", block: "b2", command: "false", exit: 1 });
    await userEvent.click(await screen.findByText("Failed block · reviewer"));
    await screen.findByTestId("tile-p2");
    await screen.findByText("Nothing needs you");
    expect(screen.getByTestId("tab-tab-2")).toHaveAttribute("data-needs-you", "false");
  });

  it("hidden_app_window_bounces_even_when_the_page_keeps_focus", async () => {
    // A web view can keep document focus after its app is hidden (Cmd+H).
    stubFocus(true);
    const source = twoTabs();
    render(<App source={source} panels={{ navigator: true, history: false }} />);
    await waitFor(() => expect(screen.getByTestId("tile-p1")).toBeVisible());
    source.emitWindowFocus(false);
    source.emitNotification({ kind: "failed", pane: "p1", block: "b1", command: "false", exit: 1 });
    await waitFor(() => expect(source.calls.bounce).toBe(1));
    expect(source.calls.notify).toEqual([{ title: "builder", body: "false exited 1", pane: "p1" }]);
  });

  it("reacts_only_to_unseen_panes", async () => {
    stubFocus(true);
    const source = twoTabs();
    render(<App source={source} panels={{ navigator: true, history: false }} />);
    await waitFor(() => expect(screen.getByTestId("tile-p1")).toBeVisible());

    source.emitNotification({ kind: "ask", pane: "p1", ask: "a1", prompt: "Ship it?" });
    expect(source.calls.notify).toEqual([]);
    expect(source.calls.bounce).toBe(0);

    source.emitNotification({ kind: "ask", pane: "p3", ask: "a3", prompt: "Need a review?" });
    await waitFor(() =>
      expect(source.calls.notify).toEqual([
        { title: "claude", body: "Need a review?", pane: "p3" },
      ]),
    );
    expect(source.calls.bounce).toBe(0);

    stubFocus(false);
    source.emitNotification({
      kind: "failed",
      pane: "p1",
      block: "b1",
      command: "false",
      exit: 1,
    });
    await waitFor(() =>
      expect(source.calls.notify.at(-1)).toEqual({
        title: "builder",
        body: "false exited 1",
        pane: "p1",
      }),
    );
    expect(source.calls.bounce).toBe(1);
  });

  it("reactions_are_rate_limited_per_pane", async () => {
    stubFocus(true);
    let now = 1_000_000;
    vi.spyOn(Date, "now").mockImplementation(() => now);
    const source = twoTabs();
    render(<App source={source} panels={{ navigator: true, history: false }} />);
    await waitFor(() => expect(screen.getByTestId("tile-p1")).toBeVisible());

    source.emitNotification({ kind: "ask", pane: "p3", ask: "a1", prompt: "first" });
    await waitFor(() => expect(source.calls.notify).toHaveLength(1));

    now += 2000;
    source.emitNotification({ kind: "failed", pane: "p3", block: "b3", command: "false", exit: 1 });
    source.emitNotification({ kind: "ask", pane: "p2", ask: "a2", prompt: "p2 ask" });
    await waitFor(() => expect(source.calls.notify).toHaveLength(2));
    expect(source.calls.notify.map((call) => call.pane)).toEqual(["p3", "p2"]);

    now += 3100;
    source.emitNotification({ kind: "done", pane: "p3", name: "claude" });
    await waitFor(() => expect(source.calls.notify).toHaveLength(3));
    expect(source.calls.notify.at(-1)).toEqual({ title: "claude", body: "done", pane: "p3" });
  });

  it("refused_notifications_post_nothing", async () => {
    stubFocus(false);
    const source = twoTabs();
    const withoutNotify: NotifyMock = { ...source, notify: undefined };
    render(<App source={withoutNotify} panels={{ navigator: true, history: false }} />);
    await waitFor(() => expect(screen.getByTestId("tile-p1")).toBeVisible());

    expect(() => {
      source.emitNotification({ kind: "ask", pane: "p3", ask: "a3", prompt: "Need a review?" });
    }).not.toThrow();
    await waitFor(() => expect(source.calls.bounce).toBe(1));
    expect(source.calls.notify).toEqual([]);

    source.emitDockClick();
    await waitFor(() => expect(screen.getByTestId("tile-p3")).toBeVisible());
    expect(screen.getByTestId("tile-p3").className).toMatch(/\bon\b/);

    cleanup();
    stubFocus(false);
    const rejecting = twoTabs();
    rejecting.notify = async () => {
      throw new Error("refused");
    };
    render(<App source={rejecting} panels={{ navigator: true, history: false }} />);
    await waitFor(() => expect(screen.getByTestId("tile-p1")).toBeVisible());
    expect(() => {
      rejecting.emitNotification({ kind: "ask", pane: "p3", ask: "a3", prompt: "Need a review?" });
    }).not.toThrow();
    await waitFor(() => expect(rejecting.calls.bounce).toBe(1));
    rejecting.emitDockClick();
    await waitFor(() => expect(screen.getByTestId("tile-p3")).toBeVisible());
  });

  it("dock_click_shows_the_latest_unseen_pane", async () => {
    stubFocus(true);
    const source = twoTabs();
    render(<App source={source} panels={{ navigator: true, history: false }} />);
    await waitFor(() => expect(screen.getByTestId("tile-p1")).toBeVisible());

    source.emitNotification({ kind: "ask", pane: "p3", ask: "a3", prompt: "p3" });
    source.emitNotification({ kind: "ask", pane: "p2", ask: "a2", prompt: "p2" });
    await waitFor(() => expect(source.calls.notify).toHaveLength(2));

    source.emitDockClick();
    await waitFor(() => expect(screen.getByTestId("tile-p2")).toBeVisible());
    expect(screen.getByTestId("tile-p2").className).toMatch(/\bon\b/);
    expect(screen.queryByTestId("tile-p1")).toBeNull();

    source.emitDockClick();
    await waitFor(() => expect(screen.getByTestId("tile-p3")).toBeVisible());
    expect(screen.getByTestId("tile-p3").className).toMatch(/\bon\b/);

    source.emitDockClick();
    expect(screen.getByTestId("tile-p3")).toBeVisible();
    expect(screen.queryByTestId("tile-p2")).toBeNull();
    expect(screen.queryByTestId("tile-p1")).toBeNull();
  });

  it("clicking_a_notification_shows_its_pane", async () => {
    stubFocus(true);
    const source = twoTabs();
    render(<App source={source} panels={{ navigator: true, history: false }} />);
    await waitFor(() => expect(screen.getByTestId("tile-p1")).toBeVisible());

    source.emitNotificationClick("p3");
    await waitFor(() => expect(screen.getByTestId("tile-p3")).toBeVisible());
    expect(screen.getByTestId("tab-tab-3").className).toMatch(/\bon\b/);
    expect(screen.getByTestId("tile-p3").className).toMatch(/\bon\b/);

    await source.closePane("p3");
    await waitFor(() => expect(screen.queryByTestId("tile-p3")).toBeNull());
    const shown = screen.getByTestId("tiles").querySelector(".tile.on")?.getAttribute("data-testid");
    source.emitNotificationClick("p3");
    expect(screen.getByTestId("tiles").querySelector(".tile.on")?.getAttribute("data-testid")).toBe(
      shown,
    );
    expect(screen.queryByTestId("tile-p3")).toBeNull();
  });

  it("badge_keeps_hidden_results_until_each_pane_is_viewed", async () => {
    stubFocus(false);
    const source = twoTabs();
    render(<App source={source} panels={{ navigator: true, history: false }} />);
    await screen.findByTestId("tile-p1");
    source.emitNotification({ kind: "done", pane: "p2", name: "reviewer" });
    source.emitNotification({ kind: "failed", pane: "p3", block: "b3", command: "false", exit: 1 });
    await waitFor(() => expect(source.calls.badge.at(-1)).toBe(2));

    act(() => source.emitWindowFocus(true));
    expect(source.calls.badge.at(-1)).toBe(2);
    await userEvent.click(screen.getByTestId("tab-tab-2"));
    await waitFor(() => expect(source.calls.badge.at(-1)).toBe(1));
    await userEvent.click(screen.getByTestId("tab-tab-3"));
    await waitFor(() => expect(source.calls.badge.at(-1)).toBe(0));
  });

  it("keeps a background reply on the badge until viewed", async () => {
    stubFocus(true);
    const source = twoTabs({
      panes: [{ id: "p1" }, { id: "p2", agent: { name: "claude", state: "background" } }, { id: "p3" }],
    });
    render(<App source={source} panels={{ navigator: true, history: false }} />);
    await screen.findByTestId("tile-p1");
    source.emitNotification({ kind: "agent", pane: "p2", name: "claude", state: "background" });
    await waitFor(() => expect(source.calls.badge.at(-1)).toBe(1));
    expect(source.calls.notify.at(-1)?.body).toBe("replied, background work still running");
    await userEvent.click(screen.getByTestId("tab-tab-3"));
    expect(source.calls.badge.at(-1)).toBe(1);
    await userEvent.click(screen.getByTestId("tab-tab-2"));
    await waitFor(() => expect(source.calls.badge.at(-1)).toBe(0));
  });

  it("badge_counts_each_pane_once", async () => {
    stubFocus(true);
    const source = twoTabs({
      asks: [{ id: "a2", pane: "p2", occupant: "claude", prompt: "Ship it?", choices: ["Yes"] }],
      panes: [
        { id: "p1", lines: ["p1"] },
        { id: "p2", agent: { name: "claude", state: "blocked" }, lines: ["p2"] },
        { id: "p3", lines: ["p3"] },
      ],
    });
    render(<App source={source} panels={{ navigator: true, history: false }} />);
    await screen.findByTestId("tile-p1");
    act(() => source.emitNotification({ kind: "agent", pane: "p2", name: "claude", state: "blocked" }));
    expect(source.calls.badge.at(-1)).toBe(1);
  });

  it("badge_returns_without_a_second_bounce_within_five_seconds", async () => {
    stubFocus(false);
    let now = 1_000_000;
    vi.spyOn(Date, "now").mockImplementation(() => now);
    const source = twoTabs();
    render(<App source={source} panels={{ navigator: true, history: false }} />);
    await screen.findByTestId("tile-p1");
    source.emitNotification({ kind: "done", pane: "p1", name: "builder" });
    await waitFor(() => expect(source.calls.badge.at(-1)).toBe(1));
    source.emitWindowFocus(true);
    await waitFor(() => expect(source.calls.badge.at(-1)).toBe(0));

    now += 2000;
    source.emitWindowFocus(false);
    source.emitNotification({ kind: "failed", pane: "p1", block: "b1", command: "false", exit: 1 });
    await waitFor(() => expect(source.calls.badge.at(-1)).toBe(1));
    expect(source.calls.bounce).toBe(1);
    expect(source.calls.notify).toHaveLength(1);
  });

  it("badge_drops_closed_unseen_panes", async () => {
    stubFocus(true);
    const source = twoTabs();
    render(<App source={source} panels={{ navigator: true, history: false }} />);
    await screen.findByTestId("tile-p1");
    source.emitNotification({ kind: "agent", pane: "p2", name: "claude", state: "done" });
    await waitFor(() => expect(source.calls.badge.at(-1)).toBe(1));
    await source.closePane("p2");
    await waitFor(() => expect(source.calls.badge.at(-1)).toBe(0));
  });

  it("badge_counts_asks_and_blocked_agents", async () => {
    const user = userEvent.setup();
    stubFocus(true);
    const source = createMockSource({
      shown: "p1",
      asks: [
        {
          id: "ask-1",
          pane: "p1",
          occupant: "builder",
          prompt: "Ship it?",
          choices: ["Yes", "No"],
        },
      ],
      blocks: [],
      panes: [
        { id: "p1", occupant: "builder", state: "blocked", lines: ["p1"] },
        { id: "p2", agent: { name: "claude", state: "blocked" }, lines: ["p2"] },
        { id: "p3", agent: { name: "codex", state: "done" }, lines: ["p3"] },
      ],
      tiles: { dir: "right", groups: [["p1", "p2"], ["p3"]] },
    }) as NotifyMock;
    render(<App source={source} panels={{ navigator: true, history: false }} />);
    await waitFor(() => expect(source.calls.badge.at(-1)).toBe(2));

    await user.click(screen.getByRole("button", { name: "Yes" }));
    await waitFor(() => expect(source.calls.badge.at(-1)).toBe(1));

    source.setAgent("p2", { name: "claude", state: "working" });
    await waitFor(() => expect(source.calls.badge.at(-1)).toBe(0));
  });
});
