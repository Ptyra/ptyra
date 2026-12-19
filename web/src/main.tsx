import { StrictMode, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./app/App.tsx";
import { DEFAULT_PANELS, type Panels } from "./app/state.ts";
import { createMockSource } from "./mock-source.ts";
import type { PtyraSource } from "./source.ts";
import { createTauriSource, loadPanels, savePanels } from "./tauri-source.ts";

function inTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

function Root() {
  const [source] = useState<PtyraSource>(() => (inTauri() ? createTauriSource() : createMockSource()));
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

const root = document.getElementById("root");
if (root) {
  createRoot(root).render(
    <StrictMode>
      <Root />
    </StrictMode>,
  );
}
