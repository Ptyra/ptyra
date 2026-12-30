import { copyText } from "./CopyReply.tsx";
import { useEffect, useRef, useState } from "react";
import type { SelectionAction } from "../cells/CellCanvas.tsx";
import type { PtyraSource } from "../source.ts";
import { Dialog } from "./Dialog.tsx";

type Pull = {
  number: number; title: string; url: string; head: string; base: string; draft: boolean;
  checks: "passing" | "failing" | "pending" | "none"; failed: string[]; review: string | null;
  blocked: string | null; methods: string[];
};
export type GitHubStatus = {
  repo: string; branch: string; head: string; base: string; refused: string | null;
  commits: string[]; changed: number | null; pr: Pull | null;
};

const METHODS: Record<string, string> = { squash: "Squash and merge", merge: "Merge commit", rebase: "Rebase and merge" };
const said = (error: unknown) => {
  const text = error instanceof Error ? error.message : String(error);
  return text === "Unavailable" ? "The GitHub extension did not answer. Check GitHub before trying again." : text;
};
const count = (n: number, one: string) => n + " " + one + (n === 1 ? "" : "s");
/** `null`: counting them would run the repository's own filter program. */
const changes = (n: number | null) => n === null ? "Any uncommitted changes" : count(n, "uncommitted change");

export function GitHub({ source, pane, actions, onIssue, close }: {
  source: PtyraSource; pane: string; actions: SelectionAction[];
  onIssue: (number: number) => Promise<void>; close: () => void;
}) {
  const [tab, setTab] = useState<"pull" | "issues">("pull");
  const [status, setStatus] = useState<GitHubStatus>();
  const [issues, setIssues] = useState<{ number: number; title: string }[]>();
  const [find, setFind] = useState("");
  const [form, setForm] = useState({ title: "", body: "", base: "", draft: false });
  const [method, setMethod] = useState("");
  const [failures, setFailures] = useState<string>();
  const [copied, setCopied] = useState("Copy");
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  const [done, setDone] = useState("");
  const live = useRef(true);
  useEffect(() => {
    live.current = true;
    return () => { live.current = false; };
  }, []);

  /** One thing at a time, so a double click cannot act twice. */
  async function work(label: string, job: () => Promise<void>) {
    if (busy) return;
    setBusy(label);
    setError("");
    try {
      await job();
    } catch (caught) {
      if (live.current) setError(said(caught));
    } finally {
      if (live.current) setBusy("");
    }
  }
  const ask = <T,>(action: Parameters<NonNullable<PtyraSource["github"]>>[0], params = {}) =>
    source.github!<T>(action, { pane, ...params });
  async function load() {
    const next = await ask<GitHubStatus>("status");
    if (!live.current) return;
    setFailures(undefined);
    // What the person already typed stays.
    setForm(old => ({
      ...old,
      title: old.title || (next.commits.length === 1 ? next.commits[0]! : next.branch.replace(/[-_/]+/g, " ")),
      body: old.body || (next.commits.length > 1 ? [...next.commits].reverse().map(line => "- " + line).join("\n") : ""),
      base: old.base || next.base,
    }));
    setMethod(old => next.pr?.methods.includes(old) ? old : next.pr?.methods[0] ?? "");
    setStatus(next);
  }
  useEffect(() => { void work("Reading GitHub…", load); }, [source, pane]);

  const pr = status?.pr;
  const at = { branch: status?.branch, head: status?.head };
  const creating = tab === "pull" && !!status && !pr && !status.refused;
  const create = () => work("Pushing and creating…", async () => {
    await ask("create", { ...at, ...form });
    setDone("Pull request created.");
    await load();
  });
  const merge = () => work("Merging…", async () => {
    await ask("merge", { ...at, number: pr!.number, pr_head: pr!.head, pr_base: pr!.base, method });
    setDone(`Merged #${pr!.number} into ${pr!.base}.`);
    await load();
  });
  const readFailures = () => work("Reading the logs…", async () => {
    const { text } = await ask<{ text: string }>("failures", { number: pr!.number, pr_head: pr!.head, pr_base: pr!.base });
    setCopied("Copy");
    setFailures(text);
  });
  const showIssues = () => {
    setTab("issues");
    setError("");
    if (!issues) void work("Reading issues…", async () => setIssues(await ask("issues")));
  };
  const shown = issues?.filter(issue => `#${issue.number} ${issue.title}`.toLowerCase().includes(find.trim().toLowerCase()));

  return (
    <Dialog label="GitHub" testId="github" onCancel={close} onSubmit={() => { if (creating && form.title.trim() && form.base.trim()) void create(); }}>
      <h2>GitHub{status ? <small>{status.repo} · {status.branch}</small> : null}</h2>
      <div className="settings-tabs">
        <button type="button" aria-pressed={tab === "pull"} className={tab === "pull" ? "btn" : "btn g"}
          onClick={() => { setTab("pull"); setError(""); }}>Pull request</button>
        <button type="button" aria-pressed={tab === "issues"} className={tab === "issues" ? "btn" : "btn g"} disabled={!!busy && tab === "pull"}
          onClick={showIssues}>Issues</button>
      </div>
      <div className="github-body">
        {done && tab === "pull" && <p role="status" className="github-done">{done}</p>}
        {tab === "pull" && pr && <>
          <a href={pr.url} target="_blank" rel="noreferrer"><strong>#{pr.number} {pr.title}</strong></a>
          <p className={"github-checks " + pr.checks}>
            {pr.checks === "none" ? "No checks" : "Checks " + pr.checks}
            {pr.review === "CHANGES_REQUESTED" ? " · changes requested" : pr.review === "APPROVED" ? " · approved" : ""}
            {" · into " + pr.base}
          </p>
          {pr.head !== status.head && <p className="github-warn">This pane is on a different commit than the pull request. Push or pull to match them.</p>}
          {status.changed !== 0 && <p className="github-warn">{changes(status.changed)} in this pane {status.changed === 1 ? "is" : "are"} not in it.</p>}
          {pr.failed.length > 0 && <>
            <ul>{pr.failed.map((name, i) => <li key={i}>{name}</li>)}</ul>
            {failures === undefined
              ? <button type="button" className="btn" disabled={!!busy} onClick={() => void readFailures()}>Show what failed</button>
              : <>
                <pre tabIndex={0} aria-label="What failed">{failures}</pre>
                <div className="github-row">
                  <button type="button" className="btn g" onClick={() => {
                    try { copyText(failures); setCopied("Copied"); } catch { setCopied("Copy failed"); }
                  }}>{copied}</button>
                  {actions.map(({ label, run }) => <button type="button" className="btn" key={label}
                    onClick={() => { close(); run(failures); }}>{label}</button>)}
                </div>
              </>}
          </>}
          {pr.blocked
            ? <p>Not ready to merge. {pr.blocked}</p>
            : <div className="github-row">
              <select className="search" aria-label="How to merge" value={method} disabled={!!busy} onChange={e => setMethod(e.target.value)}>
                {pr.methods.map(name => <option key={name} value={name}>{METHODS[name]}</option>)}
              </select>
              <button type="button" className="btn" disabled={!!busy || !method} onClick={() => void merge()}>Merge into {pr.base}</button>
            </div>}
        </>}
        {tab === "pull" && status && !pr && status.refused && <p>{status.refused}</p>}
        {creating && <>
          <label>Title<input className="search" value={form.title} disabled={!!busy} onChange={e => setForm({ ...form, title: e.target.value })} /></label>
          <label>Description<textarea className="search" rows={5} value={form.body} disabled={!!busy} onChange={e => setForm({ ...form, body: e.target.value })} /></label>
          <label>Into<input className="search" value={form.base} disabled={!!busy} spellCheck={false} autoCapitalize="off" onChange={e => setForm({ ...form, base: e.target.value })} /></label>
          <label className="github-check"><input type="checkbox" checked={form.draft} disabled={!!busy} onChange={e => setForm({ ...form, draft: e.target.checked })} />Draft</label>
          {status.changed !== 0 && <p className="github-warn">{changes(status.changed)} will not be included.</p>}
        </>}
        {tab === "issues" && issues && <>
          <input className="search" aria-label="Find an issue" placeholder="Find an issue" autoFocus value={find} disabled={!!busy} onChange={e => setFind(e.target.value)} />
          <p>Choose one to open it in a new worktree pane.</p>
          <div className="github-issues">
            {shown!.map(issue => <button type="button" key={issue.number} disabled={!!busy}
              onClick={() => void work("Opening a worktree…", async () => { await onIssue(issue.number); close(); })}>
              <span>#{issue.number}</span> {issue.title}</button>)}
            {!shown!.length && <p>{issues.length ? "No open issue matches." : "No open issues."}</p>}
          </div>
        </>}
        {busy && <p role="status">{busy}</p>}
        {error && <p role="alert" className="dialog-error">{error}</p>}
      </div>
      <div className="dialog-actions">
        {tab === "pull" && <button type="button" className="btn g" disabled={!!busy} onClick={() => { setDone(""); void work("Reading GitHub…", load); }}>Refresh</button>}
        <button type="button" className="btn g" autoFocus onClick={close}>Close</button>
        {creating && <button type="submit" className="btn" disabled={!!busy || !form.title.trim() || !form.base.trim()}>Push and create</button>}
      </div>
    </Dialog>
  );
}
