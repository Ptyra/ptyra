export type Color = { kind: "default" } | { kind: "indexed"; index: number } | { kind: "rgb"; r: number; g: number; b: number };
export interface Cell { text: string; width: 0 | 1 | 2; fg: Color; bg: Color;
  attrs: { bold?: boolean; dim?: boolean; italic?: boolean; strike?: boolean; blink?: boolean; inverse?: boolean; hidden?: boolean };
  underline: { style: "none" | "single" | "double" | "curly" | "dotted" | "dashed"; color?: Color }; link?: string }
export interface Screen { pane: string; seq: number; buffer: "primary" | "alt"; rows: Cell[][]; palette: [number, number, number, number][]; cursor?: { row: number; col: number; visible: boolean } }
export interface Ask { id: string; pane: string; occupant?: string; prompt: string; choices: string[] }
export interface Block { id: string; pane: string; command: string; exit: number | null; durationMs: number | null; via: string; principal: string; state: string }
export interface Agent { name: string; pane: string; state: string }   // "unknown" stays unknown
export interface TreeNode { workspace: string; tabs: { id: string; title: string; panes: { id: string; cwd?: string; occupant?: string; state?: string }[] }[] }
export interface Status { lease: string | null; server: "running" | "starting" | "down" | "refused" | "mismatch"; message?: string }
export interface PtyraSource {
  subscribe(listener: (u: { screen?: Screen; tree?: TreeNode[]; asks?: Ask[]; blocks?: Block[]; agents?: Agent[]; status?: Status; shown?: string; secret?: boolean; editor?: string | null }) => void): () => void;
  show(pane: string): Promise<void>; sendKeys(keys: string): Promise<void>; paste(text: string): Promise<void>;
  answer(askId: string, choice: string): Promise<void>; focus(): Promise<void>; resize(rows: number, cols: number): Promise<void>;
  createTab(): Promise<void>; searchBlocks(query: string): Promise<Block[]>;
  restart?(): Promise<void>;
}
