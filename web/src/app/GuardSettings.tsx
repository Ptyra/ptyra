import type { Guards } from "../source.ts";

const rules = [
  ["disk", "Erase a disk"],
  ["delete", "Delete files outside the project folder"],
  ["push", "Force push"],
  ["discard", "Throw away uncommitted work"],
] as const;

export function GuardSettings({ guards, onChange }: { guards: Guards; onChange: (guards: Guards) => void }) {
  return <div className="layout-settings">
    {rules.map(([id, label]) => <label key={id}>{label}
      <select className="search" value={guards[id]} onChange={e => onChange({ ...guards, [id]: e.target.value })}>
        <option value="block">Block</option>
        <option value="ask">Ask me</option>
        <option value="allow">Allow</option>
      </select>
    </label>)}
    <p>These catch mistakes. They do not contain an agent: a command inside a script is not seen. Codex cannot ask, so Ask me blocks there. Codex has no guardrails until you trust ptyra's hooks. Grok needs its hooks saved again.</p>
  </div>;
}
