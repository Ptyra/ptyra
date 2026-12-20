import type { Screen } from "../source.ts";
import type { Metrics } from "./render.ts";

export function terminalSelection(
  canvas: HTMLCanvasElement,
  input: HTMLTextAreaElement,
  screen: () => Screen | null,
  metrics: () => Metrics | null,
) {
  const layer = document.createElement("div");
  layer.className = "terminal-selection";
  layer.setAttribute("aria-hidden", "true");
  canvas.after(layer);
  let text = "";
  let anchor: number | undefined;

  function clear() {
    if (anchor === undefined && !layer.childElementCount) return;
    anchor = undefined;
    text = "";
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
    if (event.button !== 0) return;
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
    const rows = screen()?.rows;
    const size = metrics();
    if (anchor === undefined || end === undefined || !rows || !size) return;
    const cols = rows[0].length;
    const first = Math.min(anchor, end);
    const last = Math.max(anchor, end);
    const lines: string[] = [];
    layer.replaceChildren();
    if (first === last) { text = ""; return; }
    for (let y = Math.floor(first / cols); y * cols < last; y++) {
      const row = rows[y];
      let left = Math.max(0, first - y * cols);
      let right = Math.min(cols, last - y * cols);
      if (left && row[left]?.width === 0) left--;
      if (row[right]?.width === 0) right++;
      const line = row.slice(left, right).map(cell => cell.width === 0 ? "" : cell.text || " ").join("");
      lines.push(line.trimEnd());
      const mark = document.createElement("div");
      Object.assign(mark.style, {
        left: canvas.offsetLeft + left * size.cellW + "px",
        top: canvas.offsetTop + y * size.cellH + "px",
        width: (right - left) * size.cellW + "px",
        height: size.cellH + "px",
      });
      layer.append(mark);
    }
    text = lines.join("\n");
  }

  function finish(event: MouseEvent) {
    drag(event);
    anchor = undefined;
    window.removeEventListener("mousemove", drag);
    window.removeEventListener("mouseup", finish);
  }

  function copy(event: ClipboardEvent) {
    if (!text || !event.clipboardData) return;
    event.preventDefault();
    event.clipboardData.setData("text/plain", text);
  }

  input.addEventListener("mousedown", start);
  input.addEventListener("copy", copy);
  return {
    clear,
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
    },
  };
}
