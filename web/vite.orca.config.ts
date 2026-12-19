import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

const root = fileURLToPath(new URL(".", import.meta.url));

export default defineConfig({
  plugins: [
    react(),
    {
      name: "orca-index-html",
      enforce: "post",
      generateBundle(_options, bundle) {
        const html = bundle["orca.html"];
        if (html && html.type === "asset") {
          html.fileName = "index.html";
        }
      },
    },
  ],
  base: "./",
  build: {
    outDir: resolve(root, "../apps/orca/panel"),
    emptyOutDir: true,
    cssCodeSplit: false,
    modulePreload: false,
    rollupOptions: {
      input: resolve(root, "orca.html"),
      output: {
        codeSplitting: false,
        entryFileNames: "assets/panel.js",
        chunkFileNames: "assets/panel.js",
        assetFileNames: "assets/panel[extname]",
      },
    },
  },
});
