import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";

export type ChatChoice = { to: string; name: string; menu: string };

export function ChatMenu({
  chats,
  current,
  anchor,
  onPick,
  onClose,
}: {
  chats: ChatChoice[];
  current?: string;
  /** The button the menu hangs from. */
  anchor: HTMLElement | null;
  onPick: (to: string | null) => void;
  onClose: () => void;
}) {
  const items = [{ to: null as string | null, menu: "Off" }, ...chats.map(chat => ({ to: chat.to, menu: chat.menu }))];
  const start = Math.max(0, items.findIndex(item => item.to === (current ?? null)));
  const [at, setAt] = useState(start);
  const root = useRef<HTMLDivElement>(null);
  // The terminal or the button had the keyboard before the menu took it.
  useLayoutEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    // A tile clips what is inside it, so the menu sits on the page, kept within the window.
    const menu = root.current!;
    const box = anchor?.getBoundingClientRect();
    if (box) {
      menu.style.left = Math.max(8, Math.min(box.left, window.innerWidth - menu.offsetWidth - 8)) + "px";
      menu.style.top = Math.max(8, Math.min(box.bottom + 4, window.innerHeight - menu.offsetHeight - 8)) + "px";
    }
    return () => before?.focus();
  }, []);
  useEffect(() => {
    root.current?.querySelectorAll<HTMLElement>("[role=menuitem]")[at]?.focus();
  }, [at]);
  useEffect(() => {
    const close = (event: MouseEvent) => {
      if (!root.current?.contains(event.target as Node) && !(event.target as HTMLElement | null)?.closest?.(".phone-open")) onClose();
    };
    window.addEventListener("mousedown", close);
    window.addEventListener("resize", onClose);
    return () => {
      window.removeEventListener("mousedown", close);
      window.removeEventListener("resize", onClose);
    };
  }, [onClose]);
  return createPortal(
    <div
      ref={root}
      className="chat-menu"
      role="menu"
      aria-label="Chat from phone"
      onKeyDown={event => {
        if (event.key === "Escape" || event.key === "Tab") {
          event.preventDefault();
          event.stopPropagation();
          onClose();
        } else if (event.key === "ArrowDown") {
          event.preventDefault();
          setAt(index => (index + 1) % items.length);
        } else if (event.key === "ArrowUp") {
          event.preventDefault();
          setAt(index => (index - 1 + items.length) % items.length);
        } else if (event.key === "Home") {
          event.preventDefault();
          setAt(0);
        } else if (event.key === "End") {
          event.preventDefault();
          setAt(items.length - 1);
        }
      }}
    >
      {items.map((item, index) => (
        <button
          key={item.to ?? "off"}
          type="button"
          role="menuitem"
          tabIndex={index === at ? 0 : -1}
          aria-current={item.to === (current ?? null) ? "true" : undefined}
          onMouseDown={event => event.preventDefault()}
          onClick={() => onPick(item.to)}
        >
          {item.menu}
        </button>
      ))}
    </div>,
    document.body,
  );
}
