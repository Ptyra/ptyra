import { createServer } from "vite";
import puppeteer from "puppeteer-core";
import { existsSync } from "node:fs";

const chromeCandidates = [
  process.env.CHROME_PATH,
  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  "/Applications/Chromium.app/Contents/MacOS/Chromium",
  "/usr/bin/google-chrome",
  "/usr/bin/chromium",
  "/usr/bin/chromium-browser",
].filter(Boolean);

const executablePath = chromeCandidates.find((path) => existsSync(path));
if (!executablePath) {
  console.error("no Chrome binary found; set CHROME_PATH");
  process.exit(1);
}

const server = await createServer({
  configFile: new URL("../vite.config.ts", import.meta.url).pathname,
  server: { host: "127.0.0.1", port: 5179, strictPort: true },
});
await server.listen();
const address = server.resolvedUrls?.local[0] ?? "http://127.0.0.1:5179/";

const browser = await puppeteer.launch({
  executablePath,
  headless: true,
  args: ["--no-first-run", "--disable-extensions"],
});

try {
  const page = await browser.newPage();
  await page.setViewport({ width: 1720, height: 1200, deviceScaleFactor: 2 });
  await page.goto(new URL("bench/repaint.html", address).href, { waitUntil: "load", timeout: 120000 });
  await page.waitForFunction(() => window.__benchDone === true, { timeout: 120000 });
  const printed = await page.$eval("#out", (el) => el.textContent ?? "");
  console.log(printed);
} finally {
  await browser.close();
  await server.close();
}
