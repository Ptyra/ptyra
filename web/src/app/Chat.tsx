import { useEffect, useRef, useState } from "react";
import type { ChatFile, ChatMessage, Provider, PtyraSource } from "../source.ts";

type DraftFile = ChatFile & { data: string };
type Thread = { selection?: string; quoted?: boolean; draft: string; files: DraftFile[]; loaded?: boolean; messages: ChatMessage[]; busy?: boolean; request?: string; error?: string };
/** Text for a pane's draft. A new object is a new request, and a quiet one leaves the keyboard alone. */
export type Quote = { pane: string; text: string; quiet?: boolean };
const empty: Thread = { draft: "", files: [], messages: [] };
export const providerId = (p: Provider) => JSON.stringify([p.name, p.base]);
export const modelsOf = (p: Provider) => p.models.split(",").map(m => m.trim()).filter(Boolean);

export type Turn = { role: "user" | "assistant"; text: string };
// ponytail: newest turns that fit a fixed budget, older ones dropped; summarize them if long chats lose the thread.
export const CONTEXT_CHARS = 32_000;
export function context(messages: ChatMessage[], budget = CONTEXT_CHARS) {
  const turns: Turn[] = messages.filter(m => !m.from.startsWith("To ")).map(m => m.from === "You"
    ? { role: "user", text: m.files?.length && m.text !== m.files.map(f => f.name).join("\n") ? m.text + "\n[attached: " + m.files.map(f => f.name).join(", ") + "]" : m.text }
    : { role: "assistant", text: m.text });
  let used = 0, start = turns.length;
  while (start > 0 && used + turns[start - 1].text.length <= budget) used += turns[--start].text.length;
  return { history: turns.slice(start), total: turns.length };
}

function bytesToBase64(bytes: Uint8Array) {
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary);
}

async function readDraft(file: File): Promise<DraftFile> {
  const bytes = new Uint8Array(await file.arrayBuffer());
  if (!bytes.length || bytes.length > 8 * 1024 * 1024) throw new Error("File is empty or larger than 8 MiB.");
  const mime = file.type || "application/octet-stream";
  const data = bytesToBase64(bytes);
  return {
    name: file.name || (mime.startsWith("image/") ? "image.png" : "file"),
    mime,
    data,
    preview: mime.startsWith("image/") ? `data:${mime};base64,${data}` : undefined,
  };
}

function quotePath(path: string) {
  return `'${path.replace(/'/g, `'\\''`)}'`;
}

export function Chat({ pane, title, accent, source, providers, unavailable, configure, quote, agent }: {
  pane?: string; title?: string; accent?: string; source: PtyraSource;
  providers: Provider[]; unavailable: boolean; configure: () => void; quote?: Quote; agent?: boolean;
}) {
  const [threads, setThreads] = useState<Record<string, Thread>>({});
  const id = pane ?? "";
  const thread = threads[id] ?? empty;
  // Screen text must not run in a shell: without an agent reading the pane, an id no
  // destination has shows "Choose a destination" and holds Send until the user picks.
  const selection = thread.selection || (thread.quoted && !agent ? "choose" : "");
  const models = providers.flatMap(p => modelsOf(p).map(model => ({
    provider: p, model, id: JSON.stringify([p.base, p.name, model]),
  })));
  const api = models.find(m => m.id === selection);
  const subscriptions = { claude: "Claude Code", codex: "ChatGPT · Codex", grok: "Grok" } as const;
  const subscription = selection === "claude" || selection === "codex" || selection === "grok" ? selection : undefined;
  const target = subscription || api;
  const label = subscription ? subscriptions[subscription] : "";
  const shared = context(thread.messages);
  const log = useRef<HTMLDivElement>(null);
  const picker = useRef<HTMLInputElement>(null);
  const live = useRef<Record<string, string>>({});
  useEffect(() => {
    const node = log.current;
    if (!node) return;
    node.scrollTop = node.scrollHeight;
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => { node.scrollTop = node.scrollHeight; });
    observer.observe(node);
    return () => observer.disconnect();
  }, [id, thread.messages, thread.busy, thread.files]);
  function update(changes: Partial<Thread>, paneId = id) {
    setThreads(old => ({ ...old, [paneId]: { ...(old[paneId] ?? empty), ...changes } }));
  }
  useEffect(() => {
    if (!id || !source.history || thread.loaded) return;
    let active = true;
    source.history(id).then(messages => {
      if (active) update({ messages, loaded: true });
    }).catch(() => {
      if (active) update({ loaded: true, error: "Could not load saved chat." });
    });
    return () => { active = false; };
  }, [source, id, thread.loaded]);
  const box = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    if (!quote) return;
    const longest = Math.max(2, ...(quote.text.match(/`+/g) ?? []).map(run => run.length));
    const fence = "`".repeat(longest + 1);
    setThreads(old => {
      const was = old[quote.pane] ?? empty;
      return { ...old, [quote.pane]: { ...was, error: undefined,
        quoted: true,
        draft: (was.draft && was.draft.trimEnd() + "\n\n") + fence + "\n" + quote.text + "\n" + fence + "\n" } };
    });
    if (quote.quiet) return;
    // After the draft and a newly shown panel are on screen.
    const frame = requestAnimationFrame(() => {
      const node = box.current;
      if (!node) return;
      node.focus();
      node.setSelectionRange(node.value.length, node.value.length);
      node.scrollTop = node.scrollHeight;
    });
    return () => cancelAnimationFrame(frame);
  }, [quote]);
  async function addFiles(list: FileList | File[]) {
    try {
      const next = [...thread.files];
      for (const file of Array.from(list)) next.push(await readDraft(file));
      update({ files: next, error: undefined });
    } catch (error) {
      update({ error: error instanceof Error ? error.message : "Could not attach that file." });
    }
  }
  const missing = !!selection && !target;
  const ready = !!thread.draft.trim() || thread.files.length > 0;
  const disabled = (source.history && !thread.loaded) || missing || !pane || thread.busy || !ready || (!target && unavailable);
  async function send() {
    if (disabled || !pane) return;
    const prompt = thread.draft;
    const files = thread.files;
    const request = crypto.randomUUID();
    live.current[id] = request;
    const shown = files.map(({ name, mime, preview }) => ({ name, mime, preview }));
    const text = prompt.trim() || files.map(file => file.name).join("\n");
    const messages = [...thread.messages, { from: target ? "You" : "To " + pane, text, ...(shown.length ? { files: shown } : {}) }];
    update({ busy: true, request, error: undefined });
    // Text added from a pane while this was sending stays in the draft.
    const sent = (error?: string) => setThreads(old => {
      const draft = old[id].draft.slice(prompt.length).trimStart();
      return { ...old, [id]: { ...old[id], messages, error, draft, quoted: !!draft && old[id].quoted,
        files: [], busy: false, request: undefined, loaded: true } };
    });
    try {
      if (target) {
        if (!source.complete) throw new Error();
        const payload = files.map(({ name, mime, data }) => ({ name, mime, data }));
        const { history } = context(thread.messages);
        if (subscription) {
          const reply = await source.complete({ id: request, subscription, prompt, files: payload, history });
          if (live.current[id] !== request) return;
          messages.push({ from: label, text: reply });
        } else if (api) {
          const { provider, model } = api;
          const reply = await source.complete({ id: request, base: provider.base, saved: provider.saved ? provider.name : undefined, model, prompt, files: payload, history });
          if (live.current[id] !== request) return;
          messages.push({ from: provider.name + " · " + model, text: reply });
        }
      } else {
        const paths: string[] = [];
        for (const file of files) {
          if (!source.attach) throw new Error();
          paths.push((await source.attach({ name: file.name, mime: file.mime, data: file.data })).path);
        }
        if (live.current[id] !== request) return;
        const body = [prompt, ...paths.map(quotePath)].filter(Boolean).join(prompt && paths.length ? " " : "");
        await source.paste(pane, body);
        await source.sendKeys(pane, "\r");
      }
      if (live.current[id] !== request) return;
      try {
        await source.history?.(id, messages.slice(thread.messages.length));
        sent();
      } catch {
        sent("Sent, but chat history could not be saved.");
      }
    } catch {
      if (live.current[id] !== request) return;
      update({ busy: false, request: undefined, error: subscription ? label + " request failed. Check your CLI login in Providers or retry." : target ? "Request failed. Check the provider URL, key and model." : "Send failed. Check the pane before retrying." });
    }
  }
  function stop() {
    const request = thread.request;
    if (!request) return;
    live.current[id] = "";
    void source.cancel?.(request);
    update({ busy: false, request: undefined, error: undefined });
  }
  return <section className="chat" style={{ "--accent": accent } as React.CSSProperties} aria-label="Chat">
    <div className="chat-head"><strong>Chat · {title || pane || "No pane"}</strong>
      {target && <small className="chat-context" title="Earlier messages in this pane's chat, from every model, go with your next message.">
        {shared.history.length < shared.total ? `${shared.history.length} of ${shared.total}` : shared.total} in context</small>}
      <button type="button" className="btn g" onClick={configure}>Providers</button>
    </div>
    <select aria-label="Chat destination" className="search" value={selection} disabled={thread.busy}
      onChange={e => update({ selection: e.target.value, quoted: false, error: undefined })}>
      {missing && <option value={selection} disabled>Choose a destination</option>}
      <option value="">Terminal · {title || pane}</option>
      <optgroup label="Subscriptions">
        <option value="claude">Claude Code</option>
        <option value="codex">ChatGPT · Codex</option>
        <option value="grok">Grok</option>
      </optgroup>
      {!!models.length && <optgroup label="API models">{models.map(m => <option key={m.id} value={m.id}>{m.provider.name} · {m.model}</option>)}</optgroup>}
    </select>
    <div ref={log} role="log" className="chat-log">
      {!thread.messages.length && <p>{subscription ? "Uses your " + label + " CLI login. This pane's chat goes with each message, so any model can pick up. Replies stay here." : target ? "This pane's chat goes with each message, so any model can pick up. Replies stay here." : missing ? "Choose who to ask in the menu above." : "Send text to the active pane. Output appears in the terminal."}</p>}
      {thread.messages.map((message,i) => <div key={i}><strong>{message.from.startsWith("To ") ? "To " + (title || pane) : message.from}</strong><div>{message.text}</div>
        {message.files?.map(file => file.preview ? <img key={file.name} className="chat-thumb" alt={file.name} src={file.preview} /> : <div key={file.name}>{file.name}</div>)}
      </div>)}
      {thread.busy && <p>Sending…</p>}
    </div>
    {thread.error && <div role="alert">{thread.error}</div>}
    {!!thread.files.length && <div className="chat-files">{thread.files.map((file,i) =>
      <button type="button" key={file.name + i} className="chat-file" onClick={() => update({ files: thread.files.filter((_,k) => k !== i) })}>
        {file.preview ? <img alt="" src={file.preview} /> : null}{file.name}
      </button>)}</div>}
    <textarea ref={box} className="search" aria-label="Message" rows={3} placeholder={target ? "Ask the model…" : "Type a command or message…"}
      value={thread.draft} readOnly={thread.busy} onChange={e => update({ draft: e.target.value, error: undefined })}
      onPaste={e => {
        const items = [...(e.clipboardData?.files ?? [])];
        if (!items.length) return;
        e.preventDefault();
        void addFiles(items);
      }}
      onKeyDown={e => {
        if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
          e.preventDefault();
          void send();
        }
      }} />
    <div className="chat-foot">
      <input ref={picker} type="file" hidden multiple aria-label="Attach files" onChange={e => { if (e.target.files) void addFiles(e.target.files); e.target.value = ""; }} />
      <button type="button" className="chat-attach" disabled={thread.busy} onClick={() => picker.current?.click()} title="Attach files" aria-label="Attach">
        <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M7.25 2.5h1.5v4.75H13.5v1.5H8.75V13.5h-1.5V8.75H2.5v-1.5h4.75z" /></svg>
      </button>
      {source.dictate && <button type="button" className="chat-attach" disabled={thread.busy} title="Speak" aria-label="Speak"
        onMouseDown={e => e.preventDefault()} onClick={() => {
          box.current?.focus();
          void source.dictate?.().catch(() => update({ error: "Could not start Dictation." }));
        }}>
        <svg viewBox="0 0 16 16" aria-hidden="true">
          <rect x="5.5" y="1" width="5" height="9" rx="2.5" />
          <path d="M3 7.5a5 5 0 0 0 10 0M8 12.5V15" style={{ fill: "none" }} stroke="currentColor" strokeWidth="1.5" />
        </svg>
      </button>}
      <small>⇧ Enter · newline</small>
      {thread.busy
        ? <button type="button" className="chat-go stop" aria-label="Stop" onClick={stop}><svg viewBox="0 0 16 16" aria-hidden="true"><rect x="4" y="4" width="8" height="8" rx="1" /></svg></button>
        : <button type="button" className="chat-go play" aria-label="Send" disabled={disabled} onClick={() => void send()}><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M5 3.5v9l8-4.5z" /></svg></button>}
    </div>
  </section>;
}
