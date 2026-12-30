import { cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";
import { createMockSource } from "../mock-source.ts";
import type { ExtensionRow, TreePane } from "../source.ts";
import { App } from "./App.tsx";

afterEach(() => {
  cleanup();
  localStorage.clear();
});

const SLACK_NOTE = "Replies and commands from this pane will pass through Slack. They can contain code or secrets, and the workspace's owners may be able to read or export them. For a work account, check your employer's rules first.";
const TELEGRAM_NOTE = "Replies and commands from this pane will pass through Telegram. They can contain code or secrets, and bot chats are not end-to-end encrypted.";
const LINK = "https://api.slack.com/apps?new_app=1&manifest_json=%7B%7D";
const APP_TOKEN = "xapp-1-A1-B2-secret";
const BOT_TOKEN = "xoxb-1-C3-D4-secret";

type Workspace = {
  id: string;
  name: string;
  state: "off" | "pairing" | "connected" | "error";
  bot?: string;
  account?: string;
  code?: string;
  error?: string;
};

type SlackStatus = { link: string; workspaces: Workspace[] };

function telegramRow(): ExtensionRow {
  return {
    name: "telegram",
    version: "0.2.0",
    description: "Chat from your phone",
    kind: "service",
    state: "running",
    enabled: true,
    installed: true,
    methods: ["telegram.status", "telegram.connect", "telegram.forget"],
    claimed: ["telegram.status"],
    log: "",
  };
}

function slackRow(): ExtensionRow {
  return {
    name: "slack",
    version: "0.1.0",
    description: "Chat from Slack",
    kind: "service",
    state: "running",
    enabled: true,
    installed: true,
    methods: ["slack.status", "slack.connect", "slack.forget"],
    claimed: ["slack.status"],
    log: "",
  };
}

async function open(opts: {
  panes?: (TreePane & { lines?: string[] })[];
  tiles?: { dir: string; groups: string[][] };
  telegram?: boolean;
  slack?: boolean;
  telegramStatus?: { state: "off" | "pairing" | "connected" | "error"; bot?: string; account?: string };
  slackStatus?: SlackStatus;
} = {}) {
  const panes = opts.panes ?? [{ id: "p1", cwd: "/tmp", lines: ["p1"] }];
  const source = createMockSource({
    shown: panes[0]!.id,
    asks: [],
    blocks: [],
    panes,
    tiles: opts.tiles ?? { dir: "right", groups: [panes.map(pane => pane.id)] },
  });
  const telegramOn = !!opts.telegram;
  const slackOn = opts.slack !== false;
  const rows = [...(telegramOn ? [telegramRow()] : []), ...(slackOn ? [slackRow()] : [])];
  source.extensionEvents = async () => ({
    cursor: 1,
    snapshot: { extensions: rows },
  });
  source.extensions = async () => ({ extensions: rows });
  let telegramStatus = opts.telegramStatus ?? { state: "connected" as const, bot: "ptyra_bot", account: "mike" };
  source.telegram = (async (action: string) => {
    if (action === "status") return structuredClone(telegramStatus);
    throw new Error("unknown telegram action");
  }) as typeof source.telegram;
  let slackStatus: SlackStatus = opts.slackStatus ?? { link: LINK, workspaces: [] };
  const slack = vi.fn(async (action: string, params: Record<string, unknown> = {}) => {
    if (action === "status") return structuredClone(slackStatus);
    if (action === "connect") {
      expect(params.app_token).toBe(APP_TOKEN);
      expect(params.bot_token).toBe(BOT_TOKEN);
      const id = slackStatus.workspaces.some(row => row.id === "T1") ? "T2" : "T1";
      const name = id === "T1" ? "Acme" : "Mike's Slack";
      const bot = id === "T1" ? "ptyra" : "ptyra2";
      const code = id === "T1" ? "SLACK1" : "SLACK2";
      slackStatus = {
        link: LINK,
        workspaces: [...slackStatus.workspaces.filter(row => row.id !== id), { id, name, state: "pairing", bot, code }],
      };
      return { id, name, bot, code };
    }
    if (action === "forget") {
      slackStatus = { link: LINK, workspaces: slackStatus.workspaces.filter(row => row.id !== params.id) };
      return {};
    }
    throw new Error("unknown slack action");
  });
  source.slack = slack as typeof source.slack;
  const inner = source.paneRemote?.bind(source);
  const paneRemote = vi.fn(async (pane: string, to: string | null) => {
    if (!inner) throw new Error("paneRemote missing");
    await inner(pane, to);
  });
  source.paneRemote = paneRemote;
  render(<App source={source} />);
  const user = userEvent.setup();
  return {
    source, slack, paneRemote, user,
    setSlack: (next: SlackStatus) => { slackStatus = next; },
    setTelegram: (next: typeof telegramStatus) => { telegramStatus = next; },
  };
}

it("turns one chat on and off from the header", async () => {
  localStorage.setItem("ptyra.slack/T1.privacy", "yes");
  const { paneRemote, user, setSlack } = await open({
    slackStatus: { link: LINK, workspaces: [{ id: "T1", name: "Acme", state: "connected", bot: "ptyra", account: "mike" }] },
  });
  const phone = await screen.findByRole("button", { name: "Chat from phone" });
  expect(phone).toHaveAttribute("aria-pressed", "false");
  expect(phone).toHaveTextContent(/off/i);
  expect(phone).not.toHaveAttribute("aria-haspopup");
  await user.click(phone);
  await waitFor(() => expect(paneRemote).toHaveBeenCalledWith("p1", "slack/T1"));
  await waitFor(() => expect(phone).toHaveAttribute("aria-pressed", "true"));
  expect(phone).toHaveTextContent("Acme");
  await user.click(phone);
  await waitFor(() => expect(paneRemote).toHaveBeenCalledWith("p1", null));
  await waitFor(() => expect(phone).toHaveAttribute("aria-pressed", "false"));
  setSlack({ link: LINK, workspaces: [{ id: "T1", name: "Acme", state: "connected", bot: "ptyra", account: "mike" }] });
});

it("opens a menu of Off and each chat, usable by keyboard and closed by Escape", async () => {
  localStorage.setItem("ptyra.telegram.privacy", "yes");
  localStorage.setItem("ptyra.slack/T1.privacy", "yes");
  const { paneRemote, user } = await open({
    telegram: true,
    slackStatus: {
      link: LINK,
      workspaces: [
        { id: "T1", name: "Acme", state: "connected", bot: "ptyra", account: "mike" },
        { id: "T2", name: "Mike's Slack", state: "connected", bot: "ptyra2", account: "mike" },
      ],
    },
  });
  const phone = await screen.findByRole("button", { name: "Chat from phone" });
  expect(phone).toHaveAttribute("aria-haspopup", "menu");
  phone.focus();
  await user.keyboard("{Enter}");
  const menu = await screen.findByRole("menu", { name: "Chat from phone" });
  expect(within(menu).getByRole("menuitem", { name: "Off" })).toBeVisible();
  expect(within(menu).getByRole("menuitem", { name: "Telegram" })).toBeVisible();
  expect(within(menu).getByRole("menuitem", { name: "Acme (Slack)" })).toBeVisible();
  expect(within(menu).getByRole("menuitem", { name: "Mike's Slack (Slack)" })).toBeVisible();
  await user.keyboard("{Escape}");
  await waitFor(() => expect(screen.queryByRole("menu", { name: "Chat from phone" })).toBeNull());
  expect(paneRemote).not.toHaveBeenCalled();
  phone.focus();
  await user.keyboard("{ArrowDown}");
  await screen.findByRole("menu", { name: "Chat from phone" });
  await user.keyboard("{ArrowDown}{Enter}");
  await waitFor(() => expect(paneRemote).toHaveBeenCalledWith("p1", "telegram"));
});

it("names the chosen chat in the header", async () => {
  await open({
    telegram: true,
    panes: [{ id: "p1", cwd: "/tmp", remote: "slack/T1", lines: ["p1"] }],
    slackStatus: {
      link: LINK,
      workspaces: [{ id: "T1", name: "Acme", state: "connected", bot: "ptyra", account: "mike" }],
    },
  });
  const phone = await screen.findByRole("button", { name: "Chat from phone" });
  expect(phone).toHaveTextContent("Acme");
  expect(within(await screen.findByTestId("tile-header-p1")).getByRole("button", { name: "Chat from phone" })).toHaveTextContent("Acme");
});

it("says not connected when the pane's chat is gone and can turn it off", async () => {
  localStorage.setItem("ptyra.slack/T1.privacy", "yes");
  const { paneRemote, user } = await open({
    panes: [{ id: "p1", cwd: "/tmp", remote: "slack/T9", lines: ["p1"] }],
    slackStatus: { link: LINK, workspaces: [{ id: "T1", name: "Acme", state: "connected", bot: "ptyra", account: "mike" }] },
  });
  const phone = await screen.findByRole("button", { name: "Chat from phone" });
  expect(phone).toHaveTextContent(/not connected/i);
  await user.click(phone);
  await waitFor(() => expect(paneRemote).toHaveBeenCalledWith("p1", null));
});

it("shows each chat's own privacy note once", async () => {
  const { paneRemote, user } = await open({
    telegram: true,
    panes: [
      { id: "p1", cwd: "/tmp", lines: ["p1"] },
      { id: "p2", cwd: "/tmp", lines: ["p2"] },
    ],
    tiles: { dir: "right", groups: [["p1"], ["p2"]] },
    slackStatus: { link: LINK, workspaces: [{ id: "T1", name: "Acme", state: "connected", bot: "ptyra", account: "mike" }] },
  });
  const phones = await screen.findAllByRole("button", { name: "Chat from phone" });
  await user.click(phones[0]!);
  await user.click(await screen.findByRole("menuitem", { name: "Telegram" }));
  const telegramNote = await screen.findByRole("dialog", { name: "Chat from your phone" });
  expect(telegramNote).toHaveTextContent(TELEGRAM_NOTE);
  expect(paneRemote).not.toHaveBeenCalled();
  await user.click(within(telegramNote).getByRole("button", { name: "Turn on" }));
  await waitFor(() => expect(paneRemote).toHaveBeenCalledWith("p1", "telegram"));
  await user.click(phones[1]!);
  await user.click(await screen.findByRole("menuitem", { name: "Acme (Slack)" }));
  const slackNote = await screen.findByRole("dialog", { name: "Chat from your phone" });
  expect(slackNote).toHaveTextContent(SLACK_NOTE);
  await user.click(within(slackNote).getByRole("button", { name: "Turn on" }));
  await waitFor(() => expect(paneRemote).toHaveBeenCalledWith("p2", "slack/T1"));
  await user.click(phones[0]!);
  await user.click(await screen.findByRole("menuitem", { name: "Acme (Slack)" }));
  await waitFor(() => expect(paneRemote).toHaveBeenCalledWith("p1", "slack/T1"));
  expect(screen.queryByRole("dialog", { name: "Chat from your phone" })).toBeNull();
});

it("opens the setup link and takes both tokens in password fields that clear after use", async () => {
  const { slack, user } = await open();
  await user.click(await screen.findByRole("button", { name: "Extensions" }));
  await user.click(await screen.findByRole("button", { name: "Set up" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Slack" }));
  expect(dialog.getByText(/connections:write/)).toBeVisible();
  const link = dialog.getByRole("link");
  expect(link).toHaveAttribute("href", LINK);
  const app = dialog.getByLabelText("App-level token");
  const bot = dialog.getByLabelText("Bot token");
  expect(app).toHaveAttribute("type", "password");
  expect(bot).toHaveAttribute("type", "password");
  await user.type(app, APP_TOKEN);
  await user.type(bot, BOT_TOKEN);
  await user.click(dialog.getByRole("button", { name: "Connect" }));
  expect(slack).toHaveBeenCalledWith("connect", { app_token: APP_TOKEN, bot_token: BOT_TOKEN });
  expect(await dialog.findByText("SLACK1")).toBeVisible();
  expect(dialog.queryByDisplayValue(APP_TOKEN)).toBeNull();
  expect(dialog.queryByDisplayValue(BOT_TOKEN)).toBeNull();
  expect(screen.queryByText(APP_TOKEN)).toBeNull();
  expect(screen.queryByText(BOT_TOKEN)).toBeNull();
});

it("adds, pairs and forgets a workspace beside another", async () => {
  const { slack, user, setSlack } = await open({
    slackStatus: {
      link: LINK,
      workspaces: [{ id: "T1", name: "Acme", state: "connected", bot: "ptyra", account: "mike" }],
    },
  });
  await user.click(await screen.findByRole("button", { name: "Extensions" }));
  await user.click(await screen.findByRole("button", { name: "Set up" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Slack" }));
  expect(await dialog.findByText(/Connected as mike/)).toBeVisible();
  expect(dialog.getByText("Acme")).toBeVisible();
  await user.click(dialog.getByRole("button", { name: "Add a workspace" }));
  const app = dialog.getByLabelText("App-level token");
  const bot = dialog.getByLabelText("Bot token");
  await user.type(app, APP_TOKEN);
  await user.type(bot, BOT_TOKEN);
  await user.click(dialog.getByRole("button", { name: "Connect" }));
  expect(await dialog.findByText("SLACK2")).toBeVisible();
  setSlack({
    link: LINK,
    workspaces: [
      { id: "T1", name: "Acme", state: "connected", bot: "ptyra", account: "mike" },
      { id: "T2", name: "Mike's Slack", state: "connected", bot: "ptyra2", account: "pat" },
    ],
  });
  expect(await dialog.findByText("Mike's Slack")).toBeVisible();
  expect(dialog.getByText("Acme")).toBeVisible();
  await user.click(dialog.getAllByRole("button", { name: "Forget" })[1]!);
  await waitFor(() => expect(slack).toHaveBeenCalledWith("forget", { id: "T2" }));
  await waitFor(() => expect(dialog.queryByText("Mike's Slack")).toBeNull());
  expect(dialog.getByText("Acme")).toBeVisible();
});

it("turns that chat's panes off before Forget, and stops with an error if one stays on", async () => {
  const { slack, paneRemote, user } = await open({
    panes: [
      { id: "p1", cwd: "/tmp", remote: "slack/T1", lines: ["p1"] },
      { id: "p2", cwd: "/tmp", remote: "slack/T2", lines: ["p2"] },
    ],
    tiles: { dir: "right", groups: [["p1"], ["p2"]] },
    slackStatus: {
      link: LINK,
      workspaces: [
        { id: "T1", name: "Acme", state: "connected", bot: "ptyra", account: "mike" },
        { id: "T2", name: "Mike's Slack", state: "connected", bot: "ptyra2", account: "pat" },
      ],
    },
  });
  await user.click(await screen.findByRole("button", { name: "Extensions" }));
  await user.click(await screen.findByRole("button", { name: "Set up" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Slack" }));
  await dialog.findByText("Acme");
  paneRemote.mockRejectedValueOnce(new Error("Disconnected"));
  await user.click(dialog.getAllByRole("button", { name: "Forget" })[0]!);
  expect(await dialog.findByRole("alert")).toHaveTextContent(/p1/);
  expect(slack).not.toHaveBeenCalledWith("forget", { id: "T1" });
  await user.click(dialog.getAllByRole("button", { name: "Forget" })[0]!);
  await waitFor(() => expect(paneRemote).toHaveBeenCalledWith("p1", null));
  expect(paneRemote).not.toHaveBeenCalledWith("p2", null);
  await waitFor(() => expect(slack).toHaveBeenCalledWith("forget", { id: "T1" }));
});

it("turns every pane off with Stop chat access", async () => {
  const { paneRemote, user } = await open({
    telegram: true,
    panes: [
      { id: "p1", cwd: "/tmp", remote: "telegram", lines: ["p1"] },
      { id: "p2", cwd: "/tmp", remote: "slack/T1", lines: ["p2"] },
    ],
    tiles: { dir: "right", groups: [["p1"], ["p2"]] },
    slackStatus: { link: LINK, workspaces: [{ id: "T1", name: "Acme", state: "connected", bot: "ptyra", account: "mike" }] },
  });
  await user.click(await screen.findByRole("button", { name: "Extensions" }));
  const slackRow = within(await screen.findByTestId("extension-slack"));
  await user.click(slackRow.getByRole("button", { name: "Set up" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Slack" }));
  await user.click(dialog.getByRole("button", { name: "Stop chat access" }));
  await waitFor(() => expect(paneRemote).toHaveBeenCalledWith("p1", null));
  expect(paneRemote).toHaveBeenCalledWith("p2", null);
  expect(await dialog.findByText("Chat is off in every pane.")).toBeVisible();
});

const acme: Workspace = { id: "T1", name: "Acme", state: "connected", bot: "ptyra", account: "mike" };
const home: Workspace = { id: "T2", name: "Home", state: "connected", bot: "ptyra2", account: "mike" };

it("lists a workspace as soon as setup closes, and has no button before that", async () => {
  const { user, setSlack } = await open();
  await user.click(await screen.findByRole("button", { name: "Extensions" }));
  await user.click(await screen.findByRole("button", { name: "Set up" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Slack" }));
  expect(screen.queryByRole("button", { name: "Chat from phone", hidden: true })).toBeNull();
  setSlack({ link: LINK, workspaces: [acme] });
  await user.click(dialog.getByRole("button", { name: "Close" }));
  expect(await screen.findByRole("button", { name: "Chat from phone" })).toHaveTextContent("Off");
});

it("offers the other chats when a pane's own chat is gone", async () => {
  const { paneRemote, user } = await open({
    panes: [{ id: "p1", cwd: "/tmp", remote: "slack/T9", lines: ["p1"] }],
    slackStatus: { link: LINK, workspaces: [acme, home] },
  });
  await user.click(await screen.findByRole("button", { name: "Chat from phone" }));
  expect(await screen.findByRole("menuitem", { name: "Acme (Slack)" })).toBeVisible();
  expect(paneRemote).not.toHaveBeenCalled();
});

it("can still turn a pane off after its extension is disabled", async () => {
  const { paneRemote, user } = await open({
    slack: false,
    panes: [{ id: "p1", cwd: "/tmp", remote: "slack/T1", lines: ["p1"] }],
  });
  const phone = await screen.findByRole("button", { name: "Chat from phone" });
  expect(phone).toHaveTextContent("not connected");
  await user.click(phone);
  await waitFor(() => expect(paneRemote).toHaveBeenCalledWith("p1", null));
});

it("leaves an unconnected Telegram out beside a connected workspace", async () => {
  await open({ telegram: true, telegramStatus: { state: "off" }, slackStatus: { link: LINK, workspaces: [acme] } });
  expect(await screen.findByRole("button", { name: "Chat from phone" })).not.toHaveAttribute("aria-haspopup");
});

it("shows the note for each workspace", async () => {
  localStorage.setItem("ptyra.slack/T1.privacy", "yes");
  const { paneRemote, user } = await open({ slackStatus: { link: LINK, workspaces: [acme, home] } });
  await user.click(await screen.findByRole("button", { name: "Chat from phone" }));
  await user.click(await screen.findByRole("menuitem", { name: "Home (Slack)" }));
  expect(await screen.findByRole("dialog", { name: "Chat from your phone" })).toHaveTextContent(SLACK_NOTE);
  expect(paneRemote).not.toHaveBeenCalled();
});

it("gives the keyboard back when the menu closes", async () => {
  const { user } = await open({ slackStatus: { link: LINK, workspaces: [acme, home] } });
  const phone = await screen.findByRole("button", { name: "Chat from phone" });
  phone.focus();
  await user.keyboard("{Enter}");
  await screen.findByRole("menu");
  await user.keyboard("{Escape}");
  expect(phone).toHaveFocus();
  await user.keyboard("{Enter}{Tab}");
  await waitFor(() => expect(screen.queryByRole("menu")).toBeNull());
});
