import { useEffect, useState, type CSSProperties } from "react";
import type { Borders, Font, Guards, Look, PanelName, PtyraSource } from "../source.ts";
import { UpdateSettings, type Offer } from "./Updates.tsx";
import { Dialog } from "./Dialog.tsx";
import { defaultFont, defaultLook, LookSettings, validFont } from "./LookSettings.tsx";

import { GuardSettings } from "./GuardSettings.tsx";

import { modelsOf, providerId } from "./Chat.tsx";

export const defaultLayout: PanelName[] = ["Navigator", "Chat", "History"];
const sections = ["Border colors", "Panels", "AI providers", "Look", "Guardrails"];
const states = ["Free", "Busy", "Done", "Needs attention"];
const defaults = [...Array(4).fill(["#24db86", "#ffdf36", "#b399ff", "#ff5263"]).flat(), "#509cff", "#ffa924"];

export function loadBorders(saved: Borders | (string | null)[] = []): Borders {
  if (!Array.isArray(saved)) return saved;
  const profiles = [{ name: "Default", colors: defaults }];
  if (saved.some(Boolean)) {
    const colors = defaults.slice();
    saved.forEach((color, i) => {
      if (color) colors[i < 4 ? i * 4 : i + 12] = color;
    });
    profiles.push({ name: "Previous", colors });
  }
  return { active: 0, profiles };
}

export function BorderSettings({ colors, preview, save, close, start, source, onLaunch, onRelease }: {
  onRelease?: Offer;
  colors: Borders;
  start: number;
  source: PtyraSource;
  onLaunch: (pane: string) => Promise<void>;
  preview: (next: Borders) => void;
  save: PtyraSource["borders"];
  close: () => void;
}) {
  const [section, setSection] = useState(start);
  const [secrets, setSecrets] = useState<Record<string,string>>({});
  const [guards, setGuards] = useState<Guards | null>(null);
  const [guardsEdited, setGuardsEdited] = useState(false);
  useEffect(() => {
    let live = true;
    source.guards?.().then(saved => { if (live) setGuards(saved); }).catch(() => {});
    return () => { live = false; };
  }, [source]);
  const [look, setLook] = useState<Look>(defaultLook);
  const [lookEdited, setLookEdited] = useState(false);
  const [lookMissing, setLookMissing] = useState(!source.look);
  const [lookReady, setLookReady] = useState(!source.look);
  const [font, setFont] = useState<Font>(colors.font ?? defaultFont);
  useEffect(() => {
    if (!source.look) {
      setLookMissing(true);
      setLookReady(true);
      return;
    }
    let live = true;
    source.look().then((saved) => {
      if (!live) return;
      setLook(saved);
      setLookMissing(false);
      setLookReady(true);
    }).catch(() => {
      if (!live) return;
      setLookMissing(true);
      setLookReady(true);
    });
    return () => { live = false; };
  }, [source]);
  const [cli, setCli] = useState("claude");
  const [launchError, setLaunchError] = useState(false);
  const layout = colors.layout ?? defaultLayout;
  const providers = colors.providers ?? [];
  const providerError = providers.some((p,i) => {
    try {
      const url = new URL(p.base);
      return !p.name.trim() || !modelsOf(p).length || new Set(modelsOf(p)).size !== modelsOf(p).length ||
        providers.some((q,j) => i !== j && q.name.trim() === p.name.trim()) ||
        url.username || url.password || url.search || url.hash ||
        !(url.protocol === "https:" || (url.protocol === "http:" && ["localhost","127.0.0.1","[::1]"].includes(url.hostname)));
    } catch { return true; }
  });
  const [original] = useState(colors);
  const [error, setError] = useState(false);
  const [saving, setSaving] = useState(false);
  const { profiles, active } = colors;
  const profile = profiles[active];
  const invalid = !profile.name.trim() || profiles.some((p,i) => i !== active && p.name.trim() === profile.name.trim());
  function edit(p: typeof profile) {
    preview({ ...colors, active, profiles: profiles.map((old,i) => i === active ? p : old) });
  }
  function picker(i: number, label: string) {
    return <input type="color" aria-label={label} title={label} value={profile.colors[i]}
      onChange={event => {
        const next = profile.colors.slice();
        next[i] = event.target.value;
        edit({ ...profile, colors: next });
      }} />;
  }
  function cancel() {
    if (saving) return;
    preview(original);
    close();
  }
  async function launch(login: boolean) {
    if (!source.subscription || saving) return;
    setSaving(true);
    try {
      await onLaunch(await source.subscription(cli, login));
      preview(original);
      close();
    } catch {
      setSaving(false);
      setLaunchError(true);
    }
  }
  async function submit() {
    if (saving || invalid || providerError || !validFont(font)) return;
    setSaving(true);
    try {
      const next = providers.map(p => {
        const key = secrets[providerId(p)];
        return key === undefined ? p : { ...p, saved: !!key };
      });
      for (const p of next) {
        const key = secrets[providerId(p)];
        if (key) await source.storeKey!(p.name, p.base, key);
      }
      const settings = { ...colors, providers: next, font };
      await save?.(settings);
      if (guardsEdited) await source.guards!(guards!);
      if (lookEdited) await source.look!(look);
      preview(settings);
      for (const p of original.providers ?? []) {
        if (p.saved && !next.some(q => q.saved && providerId(p) === providerId(q)))
          await source.storeKey!(p.name, p.base, "");
      }
      close();
    } catch {
      setError(true);
      setSaving(false);
    }
  }
  return (
    <Dialog label="Settings" testId="border-settings" onCancel={cancel} onSubmit={submit}
      style={{
        "--border-4": profile.colors[16],
        "--border-5": profile.colors[17],
        "--accent": profile.colors[0],
        "--settings-busy": profile.colors[1],
        "--settings-done": profile.colors[2],
        "--settings-alert": profile.colors[3],
      } as CSSProperties}>
      <div className="settings-tabs">{(source.updates ? [...sections, "Updates"] : sections).map((name,i) => name === "Guardrails" && !guards ? null :
        <button type="button" key={name} className={section === i ? "btn" : "btn g"} onClick={() => setSection(i)}>{name}</button>)}</div>
      <div className="settings-body">
      {section === 3 && lookReady && <LookSettings source={source} look={look} lookMissing={lookMissing} font={font}
        onLook={next => { setLook(next); setLookEdited(true); }} onFont={setFont} />}
      {section === 4 && guards && <GuardSettings guards={guards} onChange={next => { setGuards(next); setGuardsEdited(true); }} />}
      {section === 5 && source.updates && <UpdateSettings updates={source.updates} onRelease={onRelease} />}
      {section === 1 && <div className="layout-settings">
        {["Left", "Right", "Bottom"].map((position,i) => <label key={position}>{position}
          <select className="search" value={layout[i]} onChange={e => {
            const next = layout.slice();
            const panel = e.target.value as PanelName;
            const other = layout.indexOf(panel);
            if (panel !== "Hidden" && other >= 0) next[other] = layout[i];
            next[i] = panel;
            preview({ ...colors, layout: next });
          }}>{[...defaultLayout, "Hidden"].map(name => <option key={name}>{name}</option>)}</select>
        </label>)}
        <p>Choosing an assigned panel swaps its position. Drag panel edges to resize.</p>
      </div>}
      {section === 2 && <div className="provider-settings">
        <fieldset disabled={saving || colors !== original || Object.keys(secrets).length > 0}>
          <legend>Subscription</legend>
          <select className="search" aria-label="Subscription provider" value={cli} onChange={e => setCli(e.target.value)}>
            <option value="claude">Anthropic · Claude Code</option>
            <option value="codex">OpenAI · Codex</option>
            <option value="grok">xAI · Grok</option>
          </select>
          <p>Finish sign-in in the new tab. Choose Claude Code, ChatGPT or Grok directly in Chat.</p>
          <div className="profile-row">
            <button type="button" className="btn" onClick={() => void launch(true)}>Sign in and open</button>
            <button type="button" className="btn g" onClick={() => void launch(false)}>Verify and open</button>
          </div>
        </fieldset>
        {launchError && <div role="alert">Could not start the subscription tab. Check the terminal connection.</div>}
        <h2>API providers</h2>
        <p>Use a Chat Completions base URL. Keys are stored in your system credential store.</p>
        {providers.map((p,i) => <fieldset key={i}>
          {(["name","base","models"] as const).map((field,j) => <label key={field}>{["Provider name","Base URL","Model IDs (comma-separated)"][j]}
            <input className="search" value={p[field]} placeholder={["My provider","https://api.example.com/v1","model-a, model-b"][j]}
              onChange={e => preview({ ...colors, providers: providers.map((q,k) => k === i ? { ...q, [field]: e.target.value, saved: field === "models" && q.saved } : q) })} />
          </label>)}
          <label>API key (optional)<input className="search" type="password" autoComplete="off" disabled={!p.name || !p.base}
            placeholder={p.saved && secrets[providerId(p)] === undefined ? "Saved · type to replace" : ""}
            value={secrets[providerId(p)] ?? ""} onChange={e => setSecrets({ ...secrets, [providerId(p)]: e.target.value })} /></label>
          {p.saved && secrets[providerId(p)] !== "" && <button type="button" className="btn g" onClick={() => setSecrets({ ...secrets, [providerId(p)]: "" })}>Forget key</button>}
          <button className="btn g" type="button" onClick={() => preview({ ...colors, providers: providers.filter((_,k) => k !== i) })}>Remove</button>
        </fieldset>)}
        <button className="btn g" type="button" onClick={() => preview({ ...colors, providers: [...providers, { name:"", base:"", models:"" }] })}>Add provider</button>
      </div>}
      {providerError && <div role="alert">Use a unique name, HTTPS or localhost base URL and distinct model IDs.</div>}
      {section === 0 &&
      <fieldset className="color-grid" disabled={saving}>
        <div className="profile-row">
          <select className="search" aria-label="Profile" value={active} disabled={invalid}
            onChange={e => preview({ ...colors, profiles, active: Number(e.target.value) })}>
            {profiles.map((p,i) => <option key={i} value={i}>{p.name}</option>)}
          </select>
          <button type="button" className="btn g" disabled={invalid} onClick={() => {
            let n = 1;
            while (profiles.some(p => p.name.trim() === "Profile " + n)) n++;
            preview({ ...colors, active: profiles.length, profiles: [...profiles, { ...profile, name: "Profile " + n }] });
          }}>New profile</button>
        </div>
        {active !== 0 && <div className="profile-row">
          <input className="search" aria-label="Profile name" value={profile.name} onChange={e => edit({ ...profile, name: e.target.value })} />
          <button type="button" className="btn g" onClick={() => preview({ ...colors, active: 0, profiles: profiles.filter((_,i) => i !== active) })}>Delete</button>
        </div>}
        {invalid && <p role="alert">Enter a unique profile name.</p>}
        <table><thead><tr><th>Position</th>{states.map(s => <th key={s}>{s}</th>)}</tr></thead>
          <tbody>{[0,1,2,3].map(i => <tr key={i}><th>Pane {i+1}</th>
            {states.map((s,j) => <td key={s}>{picker(i*4+j, "Pane " + (i+1) + " " + s)}</td>)}
          </tr>)}</tbody>
        </table>
        <div className="profile-row">
          <label>Navigator {picker(16, "Navigator")}</label>
          <label>History {picker(17, "History")}</label>
        </div>
      </fieldset>}
      </div>
      {error && <p className="dialog-error" role="alert">Could not save settings. Try again.</p>}
      <div className="dialog-actions">
        {section < 2 && <button className="btn g" type="button" disabled={saving} onClick={() => section === 0 ? edit({ ...profile, colors: defaults }) : preview({ ...colors, layout: defaultLayout })}>Reset defaults</button>}
        <span className="spacer" />
        <button className="btn g" type="button" disabled={saving} onClick={cancel}>Cancel</button>
        <button className="btn" type="submit" autoFocus disabled={saving || invalid || providerError || !validFont(font)}>Save</button>
      </div>
    </Dialog>
  );
}
