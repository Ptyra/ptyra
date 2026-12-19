import { once } from "node:events";
import { readFileSync } from "node:fs";
import { createServer } from "node:http";
import { join } from "node:path";
import { browser } from "@intendedjs/playwright";
import { steps } from "intended";
import type { OrcaPlugin } from "../../../web/src/orca/orca-source.ts";
import { panel } from "./support.ts";

declare global {
  interface Window {
    orcaRequest: OrcaPlugin["request"];
  }
}

function installOrca() {
  window.orca = {
    plugin: {
      request: window.orcaRequest,
      on(name, handler) {
        const listener = (event: Event) => handler((event as CustomEvent).detail);
        window.addEventListener(name, listener);
        return { dispose: () => window.removeEventListener(name, listener) };
      },
    },
  };
  // The init script can run before the HTML parser creates the root element.
  const observer = new MutationObserver(() => {
    if (!document.documentElement) return;
    observer.disconnect();
    document.documentElement.classList.add("dark");
    window.dispatchEvent(new CustomEvent("theme", { detail: "dark" }));
  });
  observer.observe(document, { childList: true });
}

export const dashboard = steps("the built panel in Orca", it => it.given(panel)
  .and(browser({ viewport: { width: 360, height: 720 } }))
  .and("Orca opens the panel in a relative-asset frame", async ({ page, request, events }, t) => {
    // Package validation can rebuild the bundle in parallel. Serve a stable copy.
    const files = await t.waitFor(() => new Map([
      ["index.html", "text/html"],
      ["assets/panel.js", "text/javascript"],
      ["assets/panel.css", "text/css"],
    ].map(([file, type]) => ["/frame/" + file, {
      type, body: readFileSync(join(import.meta.dirname, "../panel", file)),
    }])), { message: "Build the panel with npm --prefix web run build:orca" });
    const http = createServer((req, res) => {
      const file = files.get(req.url!);
      if (!file) return res.writeHead(404).end();
      res.writeHead(200, { "Content-Type": file.type }).end(file.body);
    });
    http.listen(0, "127.0.0.1");
    await once(http, "listening");
    t.cleanup(() => http.close());
    const address = http.address();
    if (!address || typeof address === "string") throw new Error("expected a local HTTP port");

    const openApp = t.mock.fn(() => ({ ok: true }));
    await page.exposeFunction("orcaRequest", (name, input, opts) =>
      name === "openApp" ? openApp() : request(name, input, opts));
    await page.addInitScript(installOrca);
    await page.goto(`http://127.0.0.1:${address.port}/frame/index.html`);
    events.on("post", ({ name, payload }) => {
      void page.evaluate(({ name, payload }) => {
        window.dispatchEvent(new CustomEvent(name, { detail: payload }));
      }, { name, payload });
    });
    t.cleanup(() => events.removeAllListeners("post"));
    await page.getByText("ptyra is running", { exact: true }).waitFor({ timeout: 5000 });
    return { openApp };
  }));
