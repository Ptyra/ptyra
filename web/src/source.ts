export type Color = { kind: "default" } | { kind: "indexed"; index: number } | { kind: "rgb"; r: number; g: number; b: number };
export interface Cell { text: string; width: 0 | 1 | 2; fg: Color; bg: Color;
  attrs: { bold?: boolean; dim?: boolean; italic?: boolean; strike?: boolean; blink?: boolean; inverse?: boolean; hidden?: boolean };
  underline: { style: "none" | "single" | "double" | "curly" | "dotted" | "dashed"; color?: Color }; link?: string }
type HistoryColor = [number, number, number] | null;
export interface HistoryStyle {
  start: number;
  end: number;
  fg: HistoryColor;
  bg: HistoryColor;
  attrs: Cell["attrs"];
  underline: Cell["underline"]["style"];
  underline_color: HistoryColor;
}
export interface Screen { pane: string; seq: number; buffer: "primary" | "alt"; rows: Cell[][]; palette: [number, number, number, number][]; cursor?: { row: number; col: number; visible: boolean; shape?: string } }
export interface Ask { id: string; pane: string; occupant?: string; prompt: string; choices: string[] }
export interface Block { id: string; pane: string; command: string; reported?: string | null; exit: number | null; durationMs: number | null; via: string; principal: string; state: string }
export interface Agent { name: string; pane: string; state: string }   // "unknown" stays unknown
export interface ReportedAgent { name: string; state: string }
export interface Tiles { dir: string; groups: string[][] }
export interface TreePane {
  title?: string;
  id: string;
  cwd?: string;
  occupant?: string;
  state?: string;
  agent?: ReportedAgent | null;
  zoomed?: boolean;
  host?: string;
  ssh?: string;
  remote?: string;
  reply?: boolean;
  /** The last message sent here came from the user's phone. */
  from_chat?: boolean;
  branch?: string;
  worktree?: string;
  labels?: { extension: string; text: string; url?: string | null }[];
}
export type ExtensionRow = {
  name: string;
  version: string;
  description: string;
  kind: string;
  state: string;
  enabled: boolean;
  installed: boolean;
  methods: string[];
  claimed: string[];
  log: string;
}
export interface TreeNode { workspace: string; name?: string; tabs: { id: string; title: string; tiles?: Tiles | null; panes: TreePane[] }[] }
export interface Status { lease: string | null; server: "running" | "starting" | "down" | "refused" | "mismatch"; message?: string }
export type Notification =
  | { kind: "ask"; pane: string; ask: string; prompt: string }
  | { kind: "failed"; pane: string; block: string; command: string; exit: number }
  | { kind: "done"; pane: string; name: string }
  | { kind: "agent"; pane: string; name: string; state: "blocked" | "background" | "done" };
export type SourceUpdate = {
  pane?: string;
  screen?: Screen;
  tree?: TreeNode[];
  asks?: Ask[];
  blocks?: Block[];
  agents?: Agent[];
  status?: Status;
  shown?: string;
  secret?: boolean;
  editor?: string | null;
  scrollback_rows?: number;
  /// The program in this pane takes the wheel.
  wheel?: boolean;
  /// The program in this pane takes the mouse.
  mouse?: boolean;
};
export type MouseInput = {
  row: number;
  col: number;
  action: "press" | "move" | "release";
  button: "left" | "middle" | "right";
  ctrl: boolean;
  alt: boolean;
};
export type ChatFile = { name: string; mime: string; path?: string; preview?: string };
export type ChatMessage = { from: string; text: string; files?: ChatFile[] };
export type Provider = { saved?: boolean; name: string; base: string; models: string };
export type PanelName = "Navigator" | "Chat" | "History" | "Hidden";
export type Font = { family: string; size: number };
export type Guards = Record<"disk" | "delete" | "push" | "discard", "block" | "ask" | "allow">;
export type LookColors = { name: string; foreground: string; background: string; cursor: string; ansi: string[] };
export type Look = { colors: LookColors | null; prompt: { style: "shell" | "simple" | "two-line"; items: ("path" | "branch" | "time" | "duration")[] } };
export type Borders = { layout?: PanelName[]; providers?: Provider[]; font?: Font; active: number; profiles: { name: string; colors: string[] }[] };
export type UpdateStatus = {
  app: string;
  server: string | null;
  autoCheck: boolean;
  canInstall: boolean;
  canRestart: boolean;
};
export type Release = { version: string; notes: string };
export interface Updates {
  status(): Promise<UpdateStatus>;
  setAutoCheck(enabled: boolean): Promise<void>;
  check(): Promise<Release | null>;
  install(version: string, progress: (message: string) => void): Promise<void>;
  restartServer(): Promise<void>;
}

export interface PtyraSource {
  dictate?(): Promise<void>;
  updates?: Updates;
  history?(pane: string, append?: ChatMessage[]): Promise<ChatMessage[]>;
  storeKey?(name: string, base: string, key: string): Promise<void>;
  subscription?(provider: string, login: boolean): Promise<string>;
  attach?(file: { name: string; mime: string; data: string }): Promise<{ path: string; name: string; mime: string }>;
  cancel?(id: string): Promise<void>;
  complete?(chat: { id?: string; files?: { name: string; mime: string; data: string }[]; subscription: "claude" | "codex" | "grok"; prompt: string; history?: { role: "user" | "assistant"; text: string }[] } | { id?: string; files?: { name: string; mime: string; data: string }[]; base: string; model: string; prompt: string; saved?: string; history?: { role: "user" | "assistant"; text: string }[] }): Promise<string>;
  rename?(kind: "workspace" | "tab" | "pane", id: string, title: string): Promise<void>;
  borders?(save?: Borders): Promise<Borders | (string | null)[]>;
  look?(save?: Look): Promise<Look>;
  guards?(save?: Guards): Promise<Guards>;
  itermColors?(): Promise<LookColors | null>;
  subscribe(listener: (u: SourceUpdate) => void): () => void;
  show?(pane: string): Promise<void>;
  openTile(pane: string): Promise<void>;
  closeTile(pane: string): Promise<void>;
  scroll?(pane: string, rows: number, delta: number): Promise<{ top: number; lines: string[]; styles?: HistoryStyle[][] } | null>;
  wheel?(pane: string, row: number, col: number, lines: number): Promise<void>;
  mouse?(pane: string, event: MouseInput): Promise<void>;
  sendKeys(pane: string, keys: string): Promise<void>;
  paste(pane: string, text: string): Promise<void>;
  answer(pane: string, askId: string, choice: string): Promise<void>;
  focus(pane: string): Promise<void>;
  resize(pane: string, rows: number, cols: number): Promise<void>;
  split(pane: string, direction: string, ssh?: string, branch?: string, base?: string): Promise<string>;
  closePane(pane: string): Promise<void>;
  zoom(pane: string): Promise<void>;
  recentDestinations(): Promise<string[]>;
  rememberDestination(dest: string): Promise<void>;
  /** Returns the new tab's pane. */
  createTab(): Promise<string>;
  searchBlocks(pane: string, query: string): Promise<Block[]>;
  extensions?(): Promise<{ extensions: ExtensionRow[] }>;
  extension?(action: "install" | "uninstall" | "enable" | "disable" | "reload", name: string): Promise<void>;
  extensionEvents?(since?: number): Promise<{ cursor: number; events?: { id: number }[]; snapshot?: { extensions: ExtensionRow[] } }>;
  /** A person's action through the GitHub extension (M56). */
  github?<T>(action: "status" | "create" | "merge" | "failures" | "issues" | "issue", params: { pane: string } & Record<string, unknown>): Promise<T>;
  /** A person's action through the Telegram extension (M65). */
  telegram?<T>(action: "status" | "connect" | "forget", params?: Record<string, unknown>): Promise<T>;
  /** A person's action through the Slack extension (M66). */
  slack?<T>(action: "status" | "connect" | "forget", params?: Record<string, unknown>): Promise<T>;
  /** Reads the latest complete reply with this view's token. */
  paneReply?(pane: string): Promise<string>;
  /** Sets the one chat a pane talks to, or null for off. Only a view can do this. */
  paneRemote?(pane: string, to: string | null): Promise<void>;
  openExtension?(name: string): Promise<string>;
  restart?(): Promise<void>;
  /** Enables the app menu's split items (desktop only). */
  setSplitMenu?(right: boolean, down: boolean): Promise<void>;
  /** App menu commands such as `split-right` (desktop only). Returns an unsubscribe. */
  onMenu?(listener: (id: string) => void): () => void;
  /** The user asked to quit (desktop only). Answer with `quit`. */
  onQuit?(listener: () => void): () => void;
  /** Quit and stop the server, quit and leave it running, or null to stay. */
  quit?(stop: boolean | null): Promise<void>;
  onNotification?(listener: (n: Notification) => void): () => void;
  onDockClick?(listener: () => void): () => void;
  /** The app window became key or stopped being key. The web view's own focus can lag (desktop only). */
  onWindowFocus?(listener: (active: boolean) => void): () => void;
  onNotificationClick?(listener: (pane: string) => void): () => void;
  bounce?(): Promise<void>;
  setBadge?(count: number): Promise<void>;
  notify?(title: string, body: string, pane: string): Promise<void>;
}
