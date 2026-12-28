import type { LookColors } from "../source.ts";

export type Theme = { name: string; colors: LookColors | null };

// Tokyo Night (night): folke/tokyonight.nvim extras/kitty/tokyonight_night.conf
const tokyoNight: LookColors = {
  name: "Tokyo Night",
  foreground: "#c0caf5",
  background: "#1a1b26",
  cursor: "#c0caf5",
  ansi: [
    "#15161e", "#f7768e", "#9ece6a", "#e0af68", "#7aa2f7", "#bb9af7", "#7dcfff", "#a9b1d6",
    "#414868", "#ff899d", "#9fe044", "#faba4a", "#8db0ff", "#c7a9ff", "#a4daff", "#c0caf5",
  ],
};

// Catppuccin Mocha: catppuccin/ghostty themes/catppuccin-mocha.conf
const catppuccinMocha: LookColors = {
  name: "Catppuccin Mocha",
  foreground: "#cdd6f4",
  background: "#1e1e2e",
  cursor: "#f5e0dc",
  ansi: [
    "#45475a", "#f38ba8", "#a6e3a1", "#f9e2af", "#89b4fa", "#f5c2e7", "#94e2d5", "#a6adc8",
    "#585b70", "#f37799", "#89d88b", "#ebd391", "#74a8fc", "#f2aede", "#6bd7ca", "#bac2de",
  ],
};

// Dracula: spec.draculatheme.com ANSI palette, cursor from dracula/ghostty
const dracula: LookColors = {
  name: "Dracula",
  foreground: "#f8f8f2",
  background: "#282a36",
  cursor: "#f8f8f2",
  ansi: [
    "#21222c", "#ff5555", "#50fa7b", "#f1fa8c", "#bd93f9", "#ff79c6", "#8be9fd", "#f8f8f2",
    "#6272a4", "#ff6e6e", "#69ff94", "#ffffa5", "#d6acff", "#ff92df", "#a4ffff", "#ffffff",
  ],
};

// Nord: nordtheme/xresources src/nord
const nord: LookColors = {
  name: "Nord",
  foreground: "#d8dee9",
  background: "#2e3440",
  cursor: "#d8dee9",
  ansi: [
    "#3b4252", "#bf616a", "#a3be8c", "#ebcb8b", "#81a1c1", "#b48ead", "#88c0d0", "#e5e9f0",
    "#4c566a", "#bf616a", "#a3be8c", "#ebcb8b", "#81a1c1", "#b48ead", "#8fbcbb", "#eceff4",
  ],
};

// Solarized Dark: ethanschoonover.com/solarized and altercation/solarized xresources
const solarizedDark: LookColors = {
  name: "Solarized Dark",
  foreground: "#839496",
  background: "#002b36",
  cursor: "#93a1a1",
  ansi: [
    "#073642", "#dc322f", "#859900", "#b58900", "#268bd2", "#d33682", "#2aa198", "#eee8d5",
    "#002b36", "#cb4b16", "#586e75", "#657b83", "#839496", "#6c71c4", "#93a1a1", "#fdf6e3",
  ],
};

// Solarized Light: same Solarized values with the light background and foreground
const solarizedLight: LookColors = {
  name: "Solarized Light",
  foreground: "#657b83",
  background: "#fdf6e3",
  cursor: "#586e75",
  ansi: [
    "#eee8d5", "#dc322f", "#859900", "#b58900", "#268bd2", "#d33682", "#2aa198", "#073642",
    "#fdf6e3", "#cb4b16", "#93a1a1", "#839496", "#657b83", "#6c71c4", "#586e75", "#002b36",
  ],
};

export const themes: Theme[] = [
  { name: "Default", colors: null },
  { name: "Tokyo Night", colors: tokyoNight },
  { name: "Catppuccin Mocha", colors: catppuccinMocha },
  { name: "Dracula", colors: dracula },
  { name: "Nord", colors: nord },
  { name: "Solarized Dark", colors: solarizedDark },
  { name: "Solarized Light", colors: solarizedLight },
];

export const defaultLook = {
  colors: null,
  prompt: { style: "shell" as const, items: ["path", "branch", "duration"] as LookPromptItem[] },
};

export type LookPromptItem = "path" | "branch" | "time" | "duration";

export const promptItems: { id: LookPromptItem; label: string }[] = [
  { id: "path", label: "path" },
  { id: "branch", label: "git branch" },
  { id: "time", label: "time" },
  { id: "duration", label: "how long it took" },
];

export const ansiLabels = [
  "Black", "Red", "Green", "Yellow", "Blue", "Magenta", "Cyan", "White",
  "Bright black", "Bright red", "Bright green", "Bright yellow",
  "Bright blue", "Bright magenta", "Bright cyan", "Bright white",
];

// Today's terminal colors, used when the look has none: libghostty-vt's built-in 16
// (src/terminal/color.zig) on the app's own background (cells/render.ts).
export const todayColors: LookColors = {
  name: "Default",
  foreground: "#d8d8d8",
  background: "#101216",
  cursor: "#d8d8d8",
  ansi: [
    "#1d1f21", "#cc6666", "#b5bd68", "#f0c674", "#81a2be", "#b294bb", "#8abeb7", "#c5c8c6",
    "#666666", "#d54e53", "#b9ca4a", "#e7c547", "#7aa6da", "#c397d8", "#70c0b1", "#eaeaea",
  ],
};

export function sameColors(a: LookColors | null, b: LookColors | null): boolean {
  if (a === b) return true;
  if (!a || !b) return false;
  return a.foreground === b.foreground && a.background === b.background && a.cursor === b.cursor
    && a.ansi.length === b.ansi.length && a.ansi.every((color, i) => color === b.ansi[i]);
}

export function themeName(colors: LookColors | null): string {
  if (!colors) return "Default";
  if (colors.name === "Custom") return "Custom";
  return themes.find((theme) => sameColors(theme.colors, colors))?.name ?? "Custom";
}
