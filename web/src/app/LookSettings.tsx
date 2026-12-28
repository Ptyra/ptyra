import { useEffect, useState } from "react";
import type { Font, Look, LookColors, PtyraSource } from "../source.ts";
import { ansiLabels, defaultLook, promptItems, themeName, themes, todayColors, type LookPromptItem } from "./themes.ts";

export const defaultFont: Font = { family: "System", size: 13 };

const candidates = [
  "Menlo", "Monaco", "SF Mono", "MesloLGS NF", "JetBrains Mono", "JetBrainsMono Nerd Font",
  "Fira Code", "FiraCode Nerd Font", "Hack", "Hack Nerd Font", "Cascadia Code", "Source Code Pro",
  "IBM Plex Mono", "Consolas", "DejaVu Sans Mono", "Ubuntu Mono",
];

export function validFont(font: Font): boolean {
  if (!Number.isInteger(font.size) || font.size < 9 || font.size > 32) return false;
  const family = font.family.trim();
  if (!family) return false;
  if (/["';]/.test(family)) return false;
  for (const ch of family) {
    const code = ch.charCodeAt(0);
    if (code < 32 || code === 127) return false;
  }
  return true;
}

export function installedFonts(): string[] {
  const canvas = document.createElement("canvas");
  const ctx = canvas.getContext("2d");
  if (!ctx) return [];
  const sample = "mmmmmmmmmmlliWW";
  // Proportional fallback: many monospaced fonts are exactly as wide as the system's.
  ctx.font = "72px serif";
  const fallback = ctx.measureText(sample).width;
  return candidates.filter((name) => {
    ctx.font = `72px "${name}", serif`;
    return ctx.measureText(sample).width !== fallback;
  });
}

function colorsOf(look: Look): LookColors {
  return look.colors ?? todayColors;
}

function ordered(items: LookPromptItem[]): LookPromptItem[] {
  return promptItems.map((item) => item.id).filter((id) => items.includes(id));
}

export function LookSettings({
  source,
  look,
  lookMissing,
  font,
  onLook,
  onFont,
}: {
  source: PtyraSource;
  look: Look;
  lookMissing: boolean;
  font: Font;
  onLook: (look: Look) => void;
  onFont: (font: Font) => void;
}) {
  const [fonts] = useState(() => ["System", ...installedFonts(), "Other"]);
  const [other, setOther] = useState(font.family !== "System" && !candidates.includes(font.family) && font.family !== "Other");
  const [iterm, setIterm] = useState<LookColors | null | undefined>(undefined);
  const colors = colorsOf(look);
  const theme = themeName(look.colors);
  const familyChoice = other || (font.family !== "System" && !fonts.includes(font.family)) ? "Other" : font.family;
  useEffect(() => {
    if (!source.itermColors) {
      setIterm(null);
      return;
    }
    let live = true;
    source.itermColors().then((colors) => {
      if (live) setIterm(colors);
    }).catch(() => {
      if (live) setIterm(null);
    });
    return () => { live = false; };
  }, [source]);
  function editColors(next: LookColors) {
    onLook({ ...look, colors: { ...next, name: themeName(next) === "Custom" ? "Custom" : next.name } });
  }
  function pickTheme(name: string) {
    if (name === "Custom") return;
    const found = themes.find((item) => item.name === name);
    onLook({ ...look, colors: found?.colors ?? null });
  }
  function setItem(id: LookPromptItem, on: boolean) {
    const items = on ? ordered([...look.prompt.items, id]) : look.prompt.items.filter((item) => item !== id);
    onLook({ ...look, prompt: { ...look.prompt, items } });
  }
  const previewFont = validFont(font)
    ? `${font.size}px ${font.family === "System" ? "ui-monospace, Menlo, monospace" : `"${font.family}", monospace`}`
    : `${defaultFont.size}px ui-monospace, Menlo, monospace`;
  const bits = ([
    ["path", "~/dev/ptyra", 4], ["branch", "main", 5], ["time", "14:02", 8], ["duration", "2m 47s", 8],
  ] as const).filter(([id]) => look.prompt.items.includes(id)).map(([id, text, color], i) =>
    <span key={id} style={{ color: colors.ansi[color] }}>{i ? "  " : ""}{text}</span>);
  return (
    <div className="look-settings">
      {lookMissing && <p role="status">The server must be restarted to change colors and the prompt.</p>}
      <div className="look-preview" style={{ background: colors.background, color: colors.foreground, font: previewFont }}>
        {look.prompt.style === "two-line" ? <>
          <div>{bits}</div>
          <div><span style={{ color: colors.ansi[2] }}>❯</span> cargo test</div>
        </> : look.prompt.style === "simple" ? (
          <div>{bits}{bits.length ? " " : ""}<span style={{ color: colors.ansi[2] }}>❯</span> cargo test</div>
        ) : (
          <div>The shell's own prompt</div>
        )}
      </div>
      <fieldset disabled={lookMissing}>
        <legend>Colors</legend>
        <div className="profile-row">
          <select className="search" aria-label="Theme" value={theme} onChange={(e) => pickTheme(e.target.value)}>
            {themes.map((item) => <option key={item.name}>{item.name}</option>)}
            {theme === "Custom" && <option>Custom</option>}
          </select>
          {iterm && <button type="button" className="btn g" onClick={() => onLook({ ...look, colors: { ...iterm, name: "Custom" } })}>Import from iTerm</button>}
        </div>
        <div className="look-colors">
          {([["Text", "foreground"], ["Background", "background"], ["Cursor", "cursor"]] as const).map(([label, key]) =>
            <label key={key}>{label}
              <input type="color" aria-label={label} value={colors[key]}
                onChange={(e) => editColors({ ...colors, name: "Custom", [key]: e.target.value })} />
            </label>)}
        </div>
        <div className="look-ansi">
          {colors.ansi.map((color, i) =>
            <label key={ansiLabels[i]} title={ansiLabels[i]}>{i < 8 && ansiLabels[i]}
              <input type="color" aria-label={ansiLabels[i]} value={color}
                onChange={(e) => {
                  const ansi = colors.ansi.slice();
                  ansi[i] = e.target.value;
                  editColors({ ...colors, name: "Custom", ansi });
                }} />
            </label>)}
        </div>
      </fieldset>
      <fieldset>
        <legend>Font</legend>
        <div className="profile-row">
          <select className="search" aria-label="Font" value={familyChoice} onChange={(e) => {
            const next = e.target.value;
            setOther(next === "Other");
            onFont({ ...font, family: next === "Other" ? (font.family === "System" ? "" : font.family) : next });
          }}>
            {fonts.map((name) => <option key={name}>{name}</option>)}
          </select>
          <label>Size
            <input className="search" aria-label="Size" type="number" min={9} max={32} value={font.size}
              onChange={(e) => onFont({ ...font, size: Number(e.target.value) })} />
          </label>
        </div>
        {familyChoice === "Other" &&
          <input className="search" aria-label="Font name" value={font.family === "Other" ? "" : font.family}
            onChange={(e) => onFont({ ...font, family: e.target.value })} />}
        {!validFont(font) && <p role="alert">Use a size from 9 to 32 and a font name without quotes, semicolons, or control characters.</p>}
      </fieldset>
      <fieldset disabled={lookMissing}>
        <legend>Prompt</legend>
        <div className="look-items">{([["shell", "My shell's own"], ["simple", "Simple"], ["two-line", "Two lines"]] as const).map(([style, label]) =>
          <label key={style}>
            <input type="radio" name="prompt-style" checked={look.prompt.style === style}
              onChange={() => onLook({ ...look, prompt: { ...look.prompt, style } })} />
            {label}
          </label>)}</div>
        <div className="look-items">
          {promptItems.map((item) =>
            <label key={item.id}>
              <input type="checkbox" checked={look.prompt.items.includes(item.id)}
                onChange={(e) => setItem(item.id, e.target.checked)} />
              {item.label}
            </label>)}
        </div>
      </fieldset>
    </div>
  );
}

export { defaultLook };
