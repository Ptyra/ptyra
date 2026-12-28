import { expect, test } from "vitest";
import { keysFromEvent } from "./keys.ts";

const press = (key: string, mods: KeyboardEventInit = {}) => keysFromEvent(new KeyboardEvent("keydown", { key, ...mods }));

test("plain keys keep their bytes", () => {
  expect(press("Tab")).toBe("\t");
  expect(press("ArrowUp")).toBe("\x1b[A");
  expect(press("End")).toBe("\x1b[F");
  expect(press("Delete")).toBe("\x1b[3~");
  expect(press("PageDown")).toBe("\x1b[6~");
  expect(press("a")).toBe("a");
  expect(press("a", { ctrlKey: true })).toBe("\x01");
  expect(press("a", { altKey: true })).toBe("\x1ba");
  expect(press("ArrowLeft", { metaKey: true })).toBeNull();
  expect(press("Shift", { shiftKey: true })).toBeNull();
});

test("Shift+Tab, Insert, Ctrl+Space and Ctrl+6 reach the program", () => {
  expect(press("Tab", { shiftKey: true })).toBe("\x1b[Z");
  expect(press("Insert")).toBe("\x1b[2~");
  expect(press(" ", { ctrlKey: true })).toBe("\0");
  expect(press("6", { ctrlKey: true })).toBe("\x1e");
});

test("Option+Backspace deletes a word and Cmd+Backspace deletes to the line start", () => {
  expect(press("Backspace")).toBe("\x7f");
  expect(press("Backspace", { altKey: true })).toBe("\x1b\x7f");
  expect(press("Backspace", { metaKey: true })).toBe("\x15");
});

test("function keys send the xterm sequences", () => {
  const sent = Array.from({ length: 12 }, (_, i) => press(`F${i + 1}`));
  expect(sent).toEqual([
    "\x1bOP", "\x1bOQ", "\x1bOR", "\x1bOS", "\x1b[15~", "\x1b[17~",
    "\x1b[18~", "\x1b[19~", "\x1b[20~", "\x1b[21~", "\x1b[23~", "\x1b[24~",
  ]);
  expect(press("F1", { shiftKey: true })).toBe("\x1b[1;2P");
  expect(press("F5", { ctrlKey: true })).toBe("\x1b[15;5~");
});

test("modifiers are sent with cursor and editing keys", () => {
  expect(press("ArrowRight", { shiftKey: true })).toBe("\x1b[1;2C");
  expect(press("ArrowUp", { altKey: true })).toBe("\x1b[1;3A");
  expect(press("ArrowLeft", { ctrlKey: true })).toBe("\x1b[1;5D");
  expect(press("ArrowDown", { ctrlKey: true, shiftKey: true, altKey: true })).toBe("\x1b[1;8B");
  expect(press("Home", { ctrlKey: true })).toBe("\x1b[1;5H");
  expect(press("Delete", { shiftKey: true })).toBe("\x1b[3;2~");
});
