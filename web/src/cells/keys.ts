/** xterm's sequences: a final letter, or a number before `~`. A modifier is a second parameter. */
const LETTER_KEYS: Record<string, string> = {
  ArrowUp: "A", ArrowDown: "B", ArrowRight: "C", ArrowLeft: "D", Home: "H", End: "F",
  F1: "P", F2: "Q", F3: "R", F4: "S",
};
const NUMBER_KEYS: Record<string, number> = {
  Insert: 2, Delete: 3, PageUp: 5, PageDown: 6,
  F5: 15, F6: 17, F7: 18, F8: 19, F9: 20, F10: 21, F11: 23, F12: 24,
};

export function keysFromEvent(event: KeyboardEvent): string | null {
  if (event.isComposing) {
    return null;
  }
  if (event.metaKey) {
    // The Mac's delete-to-line-start is Ctrl+U in a terminal. Other Cmd keys belong to the app.
    return event.key === "Backspace" ? "\x15" : null;
  }
  const ctrl = event.ctrlKey;
  const alt = event.altKey;
  const key = event.key;

  if (key === "Enter") {
    return "\r";
  }
  if (key === "Backspace") {
    return alt ? "\x1b\x7f" : "\x7f";
  }
  if (key === "Tab") {
    return event.shiftKey ? "\x1b[Z" : "\t";
  }
  if (key === "Escape") {
    return "\x1b";
  }
  const mod = 1 + (event.shiftKey ? 1 : 0) + (alt ? 2 : 0) + (ctrl ? 4 : 0);
  const letter = LETTER_KEYS[key];
  if (letter) {
    if (mod > 1) return `\x1b[1;${mod}${letter}`;
    return `${/^F\d/.test(key) ? "\x1bO" : "\x1b["}${letter}`;
  }
  const number = NUMBER_KEYS[key];
  if (number) {
    return mod > 1 ? `\x1b[${number};${mod}~` : `\x1b[${number}~`;
  }
  if (key.length === 1) {
    if (ctrl) {
      if (key === " ") return "\0";
      if (key === "6") return "\x1e";
      const code = key.toUpperCase().charCodeAt(0);
      if (code >= 64 && code <= 95) {
        return String.fromCharCode(code - 64);
      }
    }
    if (alt) {
      return `\x1b${key}`;
    }
    if (!ctrl) {
      return key;
    }
  }
  return null;
}
