import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";
import { createMockSource } from "../mock-source.ts";
import { Chat, type Quote } from "./Chat.tsx";

afterEach(cleanup);

it("offers Speak only with dictation support and keeps the draft unsent", async () => {
  const user = userEvent.setup();
  const source = createMockSource();
  source.paste = vi.fn(() => new Promise<void>(() => {}));
  source.sendKeys = vi.fn();
  const chat = () => <Chat source={source} pane="p1" providers={[]} unavailable={false} configure={() => {}} />;
  const view = render(chat());
  expect(screen.queryByRole("button", { name: "Speak" })).toBeNull();
  const input = screen.getByLabelText("Message");
  let focused: Element | null = null;
  source.dictate = vi.fn(async () => { focused = document.activeElement; });
  view.rerender(chat());
  const speak = screen.getByRole("button", { name: "Speak" });
  await user.type(input, "draft");
  await user.click(screen.getByLabelText("Chat destination"));
  await user.click(speak);
  expect(source.dictate).toHaveBeenCalledTimes(1);
  expect(focused).toBe(input);
  expect(input).toHaveValue("draft");
  expect(source.paste).not.toHaveBeenCalled();
  expect(source.sendKeys).not.toHaveBeenCalled();
  await user.click(screen.getByRole("button", { name: "Send" }));
  expect(speak).toBeDisabled();
});

it("keeps drafts and delayed model replies with the pane that sent them", async () => {
  const user = userEvent.setup();
  const source = createMockSource();
  source.paste = vi.fn(async () => {});
  source.sendKeys = vi.fn(async () => {});
  let finish!: (reply: string) => void;
  source.complete = vi.fn(() => new Promise<string>(resolve => { finish = resolve; }));
  const provider = { name: "Test", base: "http://localhost:1234/v1", models: "first, second" };
  const chat = (pane: string) => <Chat source={source} pane={pane} providers={[provider]}
    unavailable={false} configure={() => {}} />;
  const view = render(chat("p1"));
  const input = screen.getByLabelText("Message");
  await user.type(input, "first line{Shift>}{Enter}{/Shift}second line");
  view.rerender(chat("p2"));
  expect(input).toHaveValue("");
  const select = screen.getByLabelText("Chat destination");
  await user.selectOptions(select, "Test · second");
  await user.type(input, "explain{Enter}");
  expect(source.complete).toHaveBeenCalledWith(expect.objectContaining({ base: provider.base, model: "second", prompt: "explain", saved: undefined }));
  view.rerender(chat("p1"));
  finish("response");
  expect(input).toHaveValue("first line\nsecond line");
  expect(select).toHaveValue("");
  await user.click(screen.getByRole("button", { name: "Send" }));
  await waitFor(() => expect(source.sendKeys).toHaveBeenCalledWith("p1", "\r"));
  expect(source.paste).toHaveBeenCalledWith("p1", "first line\nsecond line");
  expect(screen.queryByText("response")).toBeNull();
  view.rerender(chat("p2"));
  expect(select).toHaveDisplayValue("Test · second");
  expect(await screen.findByText("response")).toBeVisible();
  expect(source.sendKeys).toHaveBeenCalledTimes(1);
});

it.each([["claude", "Claude Code"], ["codex", "ChatGPT · Codex"], ["grok", "Grok"]])("routes %s to Chat without writing to the pane", async (subscription, label) => {
  const source = createMockSource();
  source.complete = vi.fn(async () => "A direct reply");
  source.paste = vi.fn();
  source.sendKeys = vi.fn();
  source.history = vi.fn(async () => []);
  const user = userEvent.setup();
  render(<Chat source={source} pane="p1" providers={[]} unavailable configure={() => {}} />);
  await user.selectOptions(screen.getByLabelText("Chat destination"), label);
  await user.type(screen.getByLabelText("Message"), "hello{Enter}");
  expect(await screen.findByText("A direct reply")).toBeVisible();
  expect(source.complete).toHaveBeenCalledWith(expect.objectContaining({subscription, prompt: "hello"}));
  expect(source.history).toHaveBeenLastCalledWith("p1", [{from:"You",text:"hello"},{from:label,text:"A direct reply"}]);
  expect(source.paste).not.toHaveBeenCalled();
  expect(source.sendKeys).not.toHaveBeenCalled();
});

it("attaches a pasted image and a chosen file, then sends their paths to the pane", async () => {
  const source = createMockSource();
  source.paste = vi.fn(async () => {});
  source.sendKeys = vi.fn(async () => {});
  source.attach = vi.fn(async (file) => ({ path: "/tmp/" + file.name, name: file.name, mime: file.mime }));
  const user = userEvent.setup();
  render(<Chat source={source} pane="p1" providers={[]} unavailable={false} configure={() => {}} />);
  const image = new File([Uint8Array.from([137, 80, 78, 71])], "shot.png", { type: "image/png" });
  const paste = new Event("paste", { bubbles: true, cancelable: true });
  Object.defineProperty(paste, "clipboardData", { value: { files: [image] } });
  screen.getByLabelText("Message").dispatchEvent(paste);
  expect(await screen.findByText("shot.png")).toBeVisible();
  const note = new File(["hello"], "note.txt", { type: "text/plain" });
  await user.upload(screen.getByLabelText("Attach files"), note);
  expect(await screen.findByText("note.txt")).toBeVisible();
  await user.type(screen.getByLabelText("Message"), "see these");
  await user.click(screen.getByRole("button", { name: "Send" }));
  await waitFor(() => expect(source.sendKeys).toHaveBeenCalledWith("p1", "\r"));
  expect(source.attach).toHaveBeenCalledTimes(2);
  expect(source.paste).toHaveBeenCalledWith("p1", "see these '/tmp/shot.png' '/tmp/note.txt'");
});

it("stops a pending model reply and ignores the late result", async () => {
  const source = createMockSource();
  let finish!: (reply: string) => void;
  source.complete = vi.fn(() => new Promise<string>(resolve => { finish = resolve; }));
  source.cancel = vi.fn(async () => {});
  const user = userEvent.setup();
  render(<Chat source={source} pane="p1" providers={[{ name: "Test", base: "http://localhost:1234/v1", models: "one" }]}
    unavailable={false} configure={() => {}} />);
  await user.selectOptions(screen.getByLabelText("Chat destination"), "Test · one");
  await user.type(screen.getByLabelText("Message"), "wait{Enter}");
  await user.click(await screen.findByRole("button", { name: "Stop" }));
  expect(source.cancel).toHaveBeenCalled();
  finish("late");
  expect(screen.queryByText("late")).toBeNull();
  expect(screen.getByRole("button", { name: "Send" })).toBeVisible();
});

it("sends the pane's chat from every model when switching models, without terminal sends", async () => {
  const source = createMockSource();
  source.history = vi.fn(async (_pane: string, append?: unknown[]) => append ? [] : [
    { from: "You", text: "name a color" }, { from: "Grok", text: "teal" }, { from: "To p1", text: "ls" },
  ]);
  source.complete = vi.fn(async () => "teal is blue-green");
  const user = userEvent.setup();
  render(<Chat source={source} pane="p1" providers={[]} unavailable configure={() => {}} />);
  await user.selectOptions(screen.getByLabelText("Chat destination"), "Claude Code");
  expect(await screen.findByText("2 in context")).toBeVisible();
  await user.type(screen.getByLabelText("Message"), "describe it{Enter}");
  expect(await screen.findByText("teal is blue-green")).toBeVisible();
  expect(source.complete).toHaveBeenCalledWith(expect.objectContaining({ subscription: "claude", prompt: "describe it",
    history: [{ role: "user", text: "name a color" }, { role: "assistant", text: "teal" }] }));
  expect(screen.getByText("4 in context")).toBeVisible();
});

it("keeps only the newest turns that fit the budget", async () => {
  const { context } = await import("./Chat.tsx");
  const messages = [{ from: "You", text: "aaaa" }, { from: "Grok", text: "bbbb" }, { from: "You", text: "cc" }];
  expect(context(messages, 6)).toEqual({ history: [{ role: "assistant", text: "bbbb" }, { role: "user", text: "cc" }], total: 3 });
});

it("adds selected text to the pane's draft, never sends it, and asks who should get it", async () => {
  const source = createMockSource();
  source.paste = vi.fn(async () => {});
  let finish!: (reply: string) => void;
  source.complete = vi.fn(() => new Promise<string>(resolve => { finish = resolve; }));
  const user = userEvent.setup();
  const chat = (quote?: Quote) => <Chat source={source} pane="p1" providers={[]} unavailable={false} configure={() => {}} quote={quote} />;
  const view = render(chat());
  const input = screen.getByLabelText("Message");
  await user.type(input, "why?");
  view.rerender(chat({ pane: "p1", text: "a ``` b" }));
  expect(input).toHaveValue("why?\n\n````\na ``` b\n````\n");
  await waitFor(() => expect(input).toHaveFocus());
  expect(screen.getByLabelText("Chat destination")).toHaveDisplayValue("Choose a destination");
  expect(screen.getByRole("button", { name: "Send" })).toBeDisabled();
  await user.type(input, "{Enter}");
  expect(source.paste).not.toHaveBeenCalled();

  await user.selectOptions(screen.getByLabelText("Chat destination"), "Claude Code");
  await user.click(screen.getByRole("button", { name: "Send" }));
  view.rerender(chat({ pane: "p1", text: "later" }));
  finish("because");
  expect(await screen.findByText("because")).toBeVisible();
  expect(input).toHaveValue("```\nlater\n```\n");
  expect(source.complete).toHaveBeenCalledTimes(1);

});

it("holds selected text back from a shell once its agent is gone or a send was in flight", async () => {
  const source = createMockSource();
  let pasted!: () => void;
  source.paste = vi.fn(() => new Promise<void>(resolve => { pasted = resolve; }));
  source.sendKeys = vi.fn(async () => {});
  const user = userEvent.setup();
  const chat = (agent: boolean, quote?: Quote) => <Chat source={source} pane="p1" providers={[]} unavailable={false} configure={() => {}} agent={agent} quote={quote} />;
  const view = render(chat(false));
  const input = screen.getByLabelText("Message");
  const destination = screen.getByLabelText("Chat destination");
  await user.type(input, "ls{Enter}");
  const quote = { pane: "p1", text: "rm x" };
  view.rerender(chat(false, quote));
  pasted();
  await waitFor(() => expect(input).toHaveValue("```\nrm x\n```\n"));
  expect(destination).toHaveDisplayValue("Choose a destination");
  view.rerender(chat(true, quote));
  expect(destination).toHaveValue("");
  view.rerender(chat(false, quote));
  await user.type(input, "{Enter}");
  expect(source.paste).toHaveBeenCalledTimes(1);
  await user.selectOptions(destination, "");
  expect(screen.getByRole("button", { name: "Send" })).toBeEnabled();
});

it("names the pane by its current title, also in earlier messages", async () => {
  const source = createMockSource();
  source.history = async () => [{ from: "To p1", text: "ls" }];
  const chat = (title?: string) => <Chat source={source} pane="p1" title={title} providers={[]} unavailable={false} configure={() => {}} />;
  const view = render(chat());
  expect(await screen.findByText("To p1")).toBeVisible();
  view.rerender(chat("Codeboard"));
  expect(screen.getByText("To Codeboard")).toBeVisible();
  expect(screen.getByRole("option", { name: "Terminal · Codeboard" })).toBeInTheDocument();
  expect(screen.queryByText(/p1/)).toBeNull();
});
