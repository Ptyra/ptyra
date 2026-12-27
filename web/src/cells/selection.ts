import type { Screen } from "../source.ts";
import type { Metrics } from "./render.ts";

export type Selected = { text: string; x: number; y: number };

export function terminalSelection(
  canvas: HTMLCanvasElement,
  input: HTMLTextAreaElement,
  screen: () => Screen | null,
  metrics: () => Metrics | null,
  onSelect: (selected: Selected | null) => void,
) {
  const layer = document.createElement("div");
  layer.className = "terminal-selection";
  layer.setAttribute("aria-hidden", "true");
  canvas.after(layer);
  let text = "";
  let anchor: number | undefined;
  let range: [number, number] | undefined;

  function clear() {
    if (anchor === undefined && !range && !text) return;
    anchor = undefined;
    range = undefined;
    text = "";
    onSelect(null);
    layer.replaceChildren();
    window.removeEventListener("mousemove", drag);
    window.removeEventListener("mouseup", finish);
  }

  function position(event: MouseEvent) {
    const rows = screen()?.rows;
    const cols = rows?.[0]?.length;
    const size = metrics();
    if (!rows || !cols || !size) return;
    const rect = canvas.getBoundingClientRect();
    const row = Math.floor((event.clientY - rect.top) / size.cellH);
    const col = Math.round((event.clientX - rect.left) / size.cellW);
    return Math.max(0, Math.min(rows.length - 1, row)) * cols + Math.max(0, Math.min(cols, col));
  }

  function start(event: MouseEvent) {
    if (event.button !== 0 || event.defaultPrevented) return;
    event.preventDefault();
    input.focus();
    clear();
    anchor = position(event);
    if (anchor === undefined) return;
    window.addEventListener("mousemove", drag);
    window.addEventListener("mouseup", finish);
  }

  function drag(event: MouseEvent) {
    const end = position(event);
    if (anchor === undefined || end === undefined) return;
    range = [Math.min(anchor, end), Math.max(anchor, end)];
    text = mark(range);
  }

  /** Highlights the range and returns the text now under it. */
  function mark([first, last]: [number, number]) {
    const rows = screen()?.rows;
    const size = metrics();
    layer.replaceChildren();
    if (first === last || !rows?.[0]?.length || !size) return "";
    const cols = rows[0].length;
    const lines: string[] = [];
    for (let y = Math.floor(first / cols); y * cols < last && rows[y]; y++) {
      const row = rows[y];
      let left = Math.max(0, first - y * cols);
      let right = Math.min(cols, last - y * cols);
      if (left && row[left]?.width === 0) left--;
      if (row[right]?.width === 0) right++;
      const line = row.slice(left, right).map(cell => cell.width === 0 ? "" : cell.text || " ").join("");
      lines.push(line.trimEnd());
      const highlight = document.createElement("div");
      Object.assign(highlight.style, {
        left: canvas.offsetLeft + left * size.cellW + "px",
        top: canvas.offsetTop + y * size.cellH + "px",
        width: (right - left) * size.cellW + "px",
        height: size.cellH + "px",
      });
      layer.append(highlight);
    }
    return lines.join("\n");
  }

  function finish(event: MouseEvent) {
    drag(event);
    anchor = undefined;
    window.removeEventListener("mousemove", drag);
    window.removeEventListener("mouseup", finish);
    if (!text.trim()) return;
    const rect = canvas.parentElement!.getBoundingClientRect();
    onSelect({ text, x: event.clientX - rect.left, y: event.clientY - rect.top });
  }

  /** New output: keep the highlight while it still covers the same text. */
  function refresh() {
    if (!range) return;
    if (mark(range) === text) return;
    if (anchor !== undefined) return clear();
    // The popup still holds the text the user chose. Only its place on screen is gone.
    range = undefined;
    layer.replaceChildren();
  }

  function copy(event: ClipboardEvent) {
    if (!text || !event.clipboardData) return;
    event.preventDefault();
    event.clipboardData.setData("text/plain", text);
  }

  input.addEventListener("mousedown", start);
  input.addEventListener("copy", copy);
  // WebKit runs a scripted copy with no DOM selection only when a page claims it here.
  const claimCopy = (event: Event) => { if (text) event.preventDefault(); };
  input.addEventListener("beforecopy", claimCopy);
  return {
    clear,
    refresh,
    copy() {
      input.focus();
      return !!text && !!document.execCommand?.("copy");
    },
    copyShortcut(event: KeyboardEvent) {
      if (!text || event.key.toLowerCase() !== "c" || !(event.metaKey || (event.ctrlKey && event.shiftKey))) return false;
      if (document.execCommand?.("copy")) event.preventDefault();
      return true;
    },
    dispose() {
      clear();
      layer.remove();
      input.removeEventListener("mousedown", start);
      input.removeEventListener("copy", copy);
      input.removeEventListener("beforecopy", claimCopy);
    },
  };
}
