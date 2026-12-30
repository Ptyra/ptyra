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

const NOTE = "Replies and commands from this pane will pass through Telegram. They can contain code or secrets, and bot chats are not end-to-end encrypted.";
const TOKEN = "123456:ABC-DEF_token";

type Status = {
  state: "off" | "pairing" | "connected" | "error";
  bot?: string;
  account?: string;
  code?: string;
  error?: string;
};

function telegramRow(): ExtensionRow {
  return {
    name: "telegram",
    version: "0.1.0",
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

async function open(opts: {
  panes?: (TreePane & { lines?: string[] })[];
  tiles?: { dir: string; groups: string[][] };
  claimed?: boolean;
  status?: Status;
} = {}) {
  const panes = opts.panes ?? [{ id: "p1", cwd: "/tmp", lines: ["p1"] }];
  const source = createMockSource({
    shown: panes[0]!.id,
    asks: [],
    blocks: [],
    panes,
    tiles: opts.tiles ?? { dir: "right", groups: [panes.map(pane => pane.id)] },
  });
  const claimed = opts.claimed !== false;
  source.extensionEvents = async () => ({
    cursor: 1,
    snapshot: { extensions: claimed ? [telegramRow()] : [] },
  });
  source.extensions = async () => ({ extensions: claimed ? [telegramRow()] : [] });
  let status: Status = opts.status ?? { state: "off" };
  const telegram = vi.fn(async (action: string, params: Record<string, unknown> = {}) => {
    if (action === "status") return structuredClone(status);
    if (action === "connect") {
      expect(params.bot_token).toBe(TOKEN);
      status = { state: "pairing", bot: "ptyra_bot", code: "AB12CD" };
      return { bot: "ptyra_bot", code: "AB12CD" };
    }
    if (action === "forget") {
      status = { state: "off" };
      return {};
    }
    throw new Error("unknown telegram action");
  });
  source.telegram = telegram as typeof source.telegram;
  const inner = source.paneRemote?.bind(source);
  const paneRemote = vi.fn(async (pane: string, to: string | null) => {
    if (!inner) throw new Error("paneRemote missing");
    await inner(pane, to);
  });
  source.paneRemote = paneRemote;
  render(<App source={source} />);
  const user = userEvent.setup();
  return { source, telegram, paneRemote, user, setStatus: (next: Status) => { status = next; } };
}

it("asks for the token, then shows the code and the connected account", async () => {
  const { telegram, user, setStatus } = await open();
  await user.click(await screen.findByRole("button", { name: "Extensions" }));
  await user.click(await screen.findByRole("button", { name: "Set up" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Telegram" }));
  expect(dialog.getByText(/two-step verification/i)).toBeVisible();
  const token = dialog.getByLabelText("Bot token");
  expect(token).toHaveValue("");
  await user.type(token, TOKEN);
  expect(token).toHaveValue(TOKEN);
  await user.click(dialog.getByRole("button", { name: "Connect" }));
  expect(telegram).toHaveBeenCalledWith("connect", { bot_token: TOKEN });
  expect(await dialog.findByText("AB12CD")).toBeVisible();
  expect(dialog.getByText(/ptyra_bot/)).toBeVisible();
  setStatus({ state: "connected", bot: "ptyra_bot", account: "mike" });
  expect(await dialog.findByText(/mike/)).toBeVisible();
});

it("keeps the token in a password field and clears it after use", async () => {
  const { user } = await open();
  await user.click(await screen.findByRole("button", { name: "Extensions" }));
  await user.click(await screen.findByRole("button", { name: "Set up" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Telegram" }));
  const token = dialog.getByLabelText("Bot token");
  expect(token).toHaveAttribute("type", "password");
  await user.type(token, TOKEN);
  expect(token).toHaveValue(TOKEN);
  expect(TOKEN.length).toBeGreaterThan(0);
  await user.click(dialog.getByRole("button", { name: "Connect" }));
  await dialog.findByText("AB12CD");
  expect(dialog.queryByDisplayValue(TOKEN)).toBeNull();
  expect(screen.queryByText(TOKEN)).toBeNull();
});

it("turns a pane on and off from the header and shows its state", async () => {
  localStorage.setItem("ptyra.telegram.privacy", "yes");
  const { paneRemote, user } = await open();
  const phone = await screen.findByRole("button", { name: "Chat from phone" });
  expect(phone).toHaveAttribute("aria-pressed", "false");
  expect(phone).toHaveTextContent(/off/i);
  await user.click(phone);
  await waitFor(() => expect(paneRemote).toHaveBeenCalledWith("p1", "telegram"));
  await waitFor(() => expect(phone).toHaveAttribute("aria-pressed", "true"));
  expect(phone).toHaveTextContent("Telegram");
  await user.click(phone);
  await waitFor(() => expect(paneRemote).toHaveBeenCalledWith("p1", null));
  await waitFor(() => expect(phone).toHaveAttribute("aria-pressed", "false"));
});

it("hides the phone button without the extension", async () => {
  await open({ claimed: true });
  expect(await screen.findByRole("button", { name: "Chat from phone" })).toBeVisible();
  cleanup();
  await open({ claimed: false });
  expect(await screen.findByTestId("tile-header-p1")).toBeVisible();
  expect(screen.getByTestId("tile-header-p1").textContent).not.toBe("");
  expect(screen.queryByRole("button", { name: "Chat from phone" })).toBeNull();
});

it("disables the phone button on an ssh pane and says why", async () => {
  await open({ panes: [{ id: "p1", cwd: "/tmp", ssh: "mac-mini", lines: ["p1"] }] });
  const phone = await screen.findByRole("button", { name: "Chat from phone" });
  expect(phone).toBeDisabled();
  expect(phone.getAttribute("title") || phone.getAttribute("aria-description") || "").not.toBe("");
  expect((phone.getAttribute("title") ?? "") + (phone.getAttribute("aria-label") ?? "")).toMatch(/ssh/i);
});

it("shows the privacy note the first time a pane is turned on", async () => {
  const { paneRemote, user } = await open({
    panes: [
      { id: "p1", cwd: "/tmp", lines: ["p1"] },
      { id: "p2", cwd: "/tmp", lines: ["p2"] },
    ],
    tiles: { dir: "right", groups: [["p1"], ["p2"]] },
  });
  const phones = await screen.findAllByRole("button", { name: "Chat from phone" });
  expect(phones).toHaveLength(2);
  await user.click(phones[0]!);
  const note = await screen.findByRole("dialog", { name: "Chat from your phone" });
  expect(note).toHaveTextContent(NOTE);
  expect(paneRemote).not.toHaveBeenCalled();
  await user.click(within(note).getByRole("button", { name: "Turn on" }));
  await waitFor(() => expect(paneRemote).toHaveBeenCalledWith("p1", "telegram"));
  await user.click(phones[1]!);
  await waitFor(() => expect(paneRemote).toHaveBeenCalledWith("p2", "telegram"));
  expect(screen.queryByRole("dialog", { name: "Chat from your phone" })).toBeNull();
});

it("turns every pane off with Stop chat access", async () => {
  localStorage.setItem("ptyra.telegram.privacy", "yes");
  const { paneRemote, user } = await open({
    panes: [
      { id: "p1", cwd: "/tmp", remote: "telegram", lines: ["p1"] },
      { id: "p2", cwd: "/tmp", remote: "telegram", lines: ["p2"] },
    ],
    tiles: { dir: "right", groups: [["p1"], ["p2"]] },
    status: { state: "connected", bot: "ptyra_bot", account: "mike" },
  });
  const phones = await screen.findAllByRole("button", { name: "Chat from phone" });
  expect(phones.every(button => button.getAttribute("aria-pressed") === "true")).toBe(true);
  await user.click(screen.getByRole("button", { name: "Extensions" }));
  await user.click(await screen.findByRole("button", { name: "Set up" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Telegram" }));
  await user.click(dialog.getByRole("button", { name: "Stop chat access" }));
  await waitFor(() => expect(paneRemote).toHaveBeenCalledWith("p1", null));
  expect(paneRemote).toHaveBeenCalledWith("p2", null);
  await waitFor(() => {
    expect(screen.getAllByRole("button", { name: "Chat from phone" })
      .every(button => button.getAttribute("aria-pressed") === "false")).toBe(true);
  });
});

it("says when Stop chat access worked, and names a pane it could not turn off", async () => {
  const { paneRemote, user } = await open({
    panes: [{ id: "p1", cwd: "/tmp", remote: "telegram", lines: ["p1"] }],
    status: { state: "connected", bot: "ptyra_bot", account: "mike" },
  });
  await user.click(await screen.findByRole("button", { name: "Extensions" }));
  await user.click(await screen.findByRole("button", { name: "Set up" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Telegram" }));
  await dialog.findByText(/Connected as/);
  expect(dialog.queryByText(/Paste the token/)).toBeNull();
  paneRemote.mockRejectedValueOnce(new Error("Disconnected"));
  await user.click(dialog.getByRole("button", { name: "Stop chat access" }));
  expect(await dialog.findByRole("alert")).toHaveTextContent("Chat is still on for p1");
  await user.click(dialog.getByRole("button", { name: "Stop chat access" }));
  expect(await dialog.findByText("Chat is off in every pane.")).toBeVisible();
  expect(dialog.queryByRole("alert")).toBeNull();
});

it("marks the pane whose last message came from the phone", async () => {
  await open({
    panes: [
      { id: "p1", cwd: "/tmp", remote: "telegram", from_chat: true, lines: ["p1"] },
      { id: "p2", cwd: "/tmp", remote: "telegram", lines: ["p2"] },
    ],
    tiles: { dir: "right", groups: [["p1"], ["p2"]] },
  });
  expect(within(await screen.findByTestId("tile-header-p1")).getByText("from phone")).toBeVisible();
  expect(within(screen.getByTestId("tile-header-p2")).queryByText("from phone")).toBeNull();
});

it("turns its panes off before Forget", async () => {
  const { telegram, paneRemote, user } = await open({
    panes: [{ id: "p1", cwd: "/tmp", remote: "telegram", lines: ["p1"] }],
    status: { state: "connected", bot: "ptyra_bot", account: "mike" },
  });
  await user.click(await screen.findByRole("button", { name: "Extensions" }));
  await user.click(await screen.findByRole("button", { name: "Set up" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Telegram" }));
  await user.click(await dialog.findByRole("button", { name: "Forget" }));
  await waitFor(() => expect(telegram).toHaveBeenCalledWith("forget", {}));
  expect(paneRemote).toHaveBeenCalledWith("p1", null);
});
