import { invoke } from "@tauri-apps/api/core";
import { StrictMode, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./app/App.tsx";
import { DEFAULT_PANELS, type Panels } from "./app/state.ts";
import { createBrowserSource } from "./browser-source.ts";
import type { PtyraSource } from "./source.ts";
import { createTauriSource, loadPanels, savePanels } from "./tauri-source.ts";

function inTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

function applyAppearance(): void {
  const html = document.documentElement;
  const light = window.matchMedia?.("(prefers-color-scheme: light)").matches ?? false;
  html.classList.toggle("light", light);
  html.classList.toggle("dark", !light);
}

let browserKey = "";

function Root() {
  const [source] = useState<PtyraSource>(() => (inTauri() ? createTauriSource() : createBrowserSource(browserKey)));
  const [panels, setPanels] = useState<Panels>(DEFAULT_PANELS);

  useEffect(() => {
    if (!inTauri()) {
      return;
    }
    void loadPanels().then(setPanels);
  }, []);

  return (
    <App
      source={source}
      panels={panels}
      onPanelsChange={(next) => {
        setPanels(next);
        if (inTauri()) {
          void savePanels(next);
        }
      }}
    />
  );
}

async function boot(): Promise<void> {
  const root = document.getElementById("root");
  if (!root) {
    return;
  }
  if (!inTauri()) {
    browserKey = location.hash.slice(1) || sessionStorage.getItem("ptyraKey") || "";
    if (!/^[a-f0-9]{64}$/.test(browserKey) || (location.hostname !== "127.0.0.1" && !/^100\.(6[4-9]|[7-9][0-9]|1[01][0-9]|12[0-7])\.\d+\.\d+$/.test(location.hostname))) {
      root.style.cssText = "color:white;font:16px system-ui;display:grid;place-items:center";
      root.textContent = "Run npm --prefix web run browser from the project root and open the private link it prints.";
      return;
    }
    sessionStorage.setItem("ptyraKey", browserKey);
    history.replaceState(null, "", "/");
  }
  applyAppearance();
  window.matchMedia?.("(prefers-color-scheme: light)").addEventListener("change", applyAppearance);
  if (inTauri()) {
    try {
      if (await invoke<boolean>("bench_mode")) {
        const { runDeskBench } = await import("./bench.ts");
        await runDeskBench();
        return;
      }
    } catch {
      // Normal launch: bench_mode is absent or the invoke is denied.
    }
  }
  createRoot(root).render(
    <StrictMode>
      <Root />
    </StrictMode>,
  );
}

void boot();
