import { useEffect, useRef, useState } from "react";

/** The same synchronous copy event path as the selection popup, including WebKit. */
function copyText(text: string) {
  const previous = document.activeElement;
  const input = document.createElement("textarea");
  input.value = text;
  input.style.cssText = "position:fixed;opacity:0;pointer-events:none";
  const copy = (event: ClipboardEvent) => {
    event.preventDefault();
    event.clipboardData?.setData("text/plain", text);
  };
  input.addEventListener("copy", copy);
  input.addEventListener("beforecopy", event => event.preventDefault());
  document.body.append(input);
  try {
    input.focus();
    input.select();
    if (!document.execCommand?.("copy")) throw new Error("Copy failed");
  } finally {
    input.remove();
    if (previous instanceof HTMLElement) previous.focus({ preventScroll: true });
  }
}

export function CopyReply({ text }: { text: string | (() => Promise<string>) }) {
  const [feedback, setFeedback] = useState("");
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  async function copy() {
    clearTimeout(timer.current);
    try {
      if (typeof text === "string") copyText(text);
      else {
        // WebKit needs the write in the click, before the server has returned the text.
        const reply = text().then(value => new Blob([value], { type: "text/plain" }));
        void reply.catch(() => {});
        await navigator.clipboard.write([new ClipboardItem({ "text/plain": reply })]);
      }
      setFeedback("Copied");
    } catch {
      setFeedback("Copy failed");
    }
    timer.current = setTimeout(() => setFeedback(""), 1500);
  }
  return <button type="button" className="tile-btn copy-reply" aria-label="Copy reply"
    title={feedback || "Copy reply"} onMouseDown={event => event.preventDefault()} onClick={() => void copy()}>
    <svg aria-hidden="true" width="12" height="12" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5">
      {feedback === "Copied" ? <path d="m3 8 3 3 7-7" /> : <><rect x="5" y="5" width="9" height="9" rx="1" /><path d="M11 5V2H2v9h3" /></>}
    </svg><span role="status">{feedback}</span>
  </button>;
}
