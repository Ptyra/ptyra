export type Panels = { navigator: boolean; history: boolean };

export const DEFAULT_PANELS: Panels = { navigator: true, history: true };

export function stateClass(state: string | undefined): string {
  if (state === "working" || state === "background") {
    return "run";
  }
  if (state === "blocked" || state === "waiting") {
    return "wait";
  }
  if (state === "done") {
    return "done";
  }
  if (state === "idle") {
    return "idle";
  }
  return "unk";
}

export function visibleState(state: string | undefined): string {
  if (!state || state === "unknown") {
    return "unknown";
  }
  return state;
}
