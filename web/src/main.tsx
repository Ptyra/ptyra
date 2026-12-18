import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { CellCanvas } from "./cells/CellCanvas.tsx";
import { createMockSource } from "./mock-source.ts";

const source = createMockSource();
const root = document.getElementById("root");
if (root) {
  createRoot(root).render(
    <StrictMode>
      <CellCanvas source={source} />
    </StrictMode>,
  );
}
