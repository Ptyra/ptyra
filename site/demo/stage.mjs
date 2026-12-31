// Stages a demo ptyra server in a throwaway home, drives the browser UI with
// Puppeteer, and writes screenshots to site/img and a video to site/demo.mp4.
// The agents are scripted stand-ins (agent.sh); the panes, borders, questions
// and answers are the real app.
//
// Needs: cargo build --bin ptyra, npm --prefix web run build,
// Google Chrome, and ffmpeg for the video.
// Run: node site/demo/stage.mjs [--video]
import { spawn, execFileSync } from "node:child_process";
import { createRequire } from "node:module";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, realpathSync, writeFileSync } from "node:fs";
import { connect } from "node:net";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, "../..");
const require = createRequire(join(root, "web/package.json"));
const puppeteer = require("puppeteer-core");

// A fresh home per run keeps the demo server's state apart from yours. Short,
// because macOS caps Unix socket paths at 104 bytes. Nothing is ever deleted.
const home = realpathSync(mkdtempSync("/tmp/pd-"));
// The projects the panes work in, kept across runs so their paths read like real ones.
const acme = "/Users/Shared/acme";
const sock = join(home, "Library/Application Support/ptyra/ptyra.sock");
const img = join(root, "site/img");
const video = process.argv.includes("--video");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function rpc(method, params = {}) {
  return new Promise((resolve, reject) => {
    const s = connect(sock);
    let buf = "";
    s.on("data", (d) => {
      buf += d;
      if (!buf.includes("\n")) return;
      s.end();
      const reply = JSON.parse(buf);
      reply.error ? reject(new Error(`${method}: ${reply.error.message}`)) : resolve(reply.result);
    });
    s.on("error", reject);
    s.write(JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }) + "\n");
  });
}

async function run(pane, command) {
  await rpc("pane.wait_for", { pane, until: "prompt", timeout: 10000 });
  await rpc("block.run", { pane, command });
  await rpc("input.release", { pane });
}

function setupHome() {
  copyFileSync(join(here, "zshrc"), join(home, ".zshrc"));
  for (const d of ["api", "web", "infra"]) mkdirSync(join(acme, d), { recursive: true });
  if (existsSync(join(acme, "api/.git"))) return;
  const git = (args) => execFileSync("git", ["-C", join(acme, "api"), ...args], {
    env: { ...process.env, HOME: home, GIT_AUTHOR_NAME: "Dev", GIT_AUTHOR_EMAIL: "dev@example.com", GIT_COMMITTER_NAME: "Dev", GIT_COMMITTER_EMAIL: "dev@example.com" },
  });
  git(["init", "-q", "-b", "main"]);
  for (const m of ["Add auth routes", "Fix token refresh", "Add request logging", "Add rate limits"]) {
    writeFileSync(join(acme, "api/CHANGES"), m + "\n", { flag: "a" });
    git(["add", "."]);
    git(["commit", "-qm", m]);
  }
}

async function launch() {
  const env = {
    ...process.env,
    HOME: home,
    SHELL: "/bin/zsh",
    PTYRA_DEMO_BIN: join(root, "target/debug"),
    PTYRA_DEMO_DIR: here,
    PTYRA_DEMO_ACME: acme,
  };
  // The server the desktop app would start, then the browser extension installed on it.
  const ptyra = join(root, "target/debug/ptyra");
  const dir = dirname(sock);
  mkdirSync(dir, { recursive: true, mode: 0o700 });
  spawn(ptyra, ["serve"], { cwd: join(acme, "api"), env: { ...env, PTYRA_SOCKET: sock, PTYRA_STATE: dir, PTYRA_GRID_DIR: dir }, stdio: "ignore" });
  for (let i = 0; i < 50 && !existsSync(`${sock}.pid`); i++) await sleep(100);
  // Your own HOME here, because the install runs cargo.
  execFileSync(ptyra, ["extension", "install", "--from", join(root, "extensions/browser")], { env: { ...process.env, PTYRA_SOCKET: sock } });
  const child = spawn(ptyra, ["extension", "run", "browser"], { env: { ...env, PTYRA_SOCKET: sock, PTYRA_BROWSER_UI: join(root, "web/dist") }, stdio: ["ignore", "pipe", "inherit"] });
  const line = await new Promise((resolve) => child.stdout.once("data", (d) => resolve(d.toString())));
  return { child, url: line.trim().split(" ").at(-1) };
}


// Four panes: two agents working, a plain shell, and an agent that asks before acting.
async function stageScene() {
  const [first] = await rpc("pane.list");
  const p = first.id;
  await rpc("workspace.rename", { workspace: first.workspace, title: "acme" });
  await rpc("tab.rename", { tab: first.tab, title: "agents" });
  await rpc("pane.wait_for", { pane: p, until: "prompt", timeout: 10000 });
  const web = (await rpc("pane.split", { pane: p, direction: "right", cwd: `${acme}/web` })).id;
  const shell = (await rpc("pane.split", { pane: p, direction: "below", cwd: `${acme}/api` })).id;
  const infra = (await rpc("pane.split", { pane: web, direction: "below", cwd: `${acme}/infra` })).id;
  for (const [pane, title] of [[p, "api"], [web, "web"], [shell, "shell"], [infra, "infra"]]) {
    await rpc("pane.rename", { pane, title });
  }
  await sleep(1200);
  await run(p, 'claude "add rate limits to the auth routes"');
  await sleep(500);
  await run(web, 'codex "refactor the nav into a menu"');
  await sleep(500);
  await run(shell, "git --no-pager log --oneline");
  await sleep(500);
  await run(infra, 'grok "add an index to orders.created_at"');
  await sleep(2500);
  await rpc("ask.open", {
    pane: infra,
    prompt: "Apply migration 0042 to staging?",
    choices: [{ label: "Yes", keys: "y\r" }, { label: "No", keys: "n\r" }],
  });
}

// Records the page in real time: Chrome sends a frame only when the screen
// changes, so each frame keeps its own timestamp and ffmpeg holds it until the next.
async function record(page, out) {
  const dir = mkdtempSync("/tmp/pd-frames-");
  const frames = [];
  const cdp = await page.createCDPSession();
  cdp.on("Page.screencastFrame", async ({ data, metadata, sessionId }) => {
    const file = join(dir, `${String(frames.length).padStart(5, "0")}.jpg`);
    writeFileSync(file, Buffer.from(data, "base64"));
    frames.push({ file, t: metadata.timestamp });
    await cdp.send("Page.screencastFrameAck", { sessionId }).catch(() => {});
  });
  await cdp.send("Page.startScreencast", { format: "jpeg", quality: 92, maxWidth: 1600, maxHeight: 1000 });
  return async () => {
    await cdp.send("Page.stopScreencast");
    const end = Date.now() / 1000;
    const list = frames
      .map((f, i) => `file '${f.file}'\nduration ${((frames[i + 1]?.t ?? end) - f.t).toFixed(3)}`)
      .join("\n");
    writeFileSync(join(dir, "list.txt"), `${list}\nfile '${frames.at(-1).file}'\n`);
    execFileSync("ffmpeg", ["-v", "error", "-y", "-f", "concat", "-safe", "0", "-i", join(dir, "list.txt"),
      "-vf", "fps=30,scale=1600:1000:flags=lanczos,format=yuv420p", "-c:v", "libx264", "-crf", "20", "-movflags", "+faststart", out]);
    console.log("video", out, frames.length, "frames");
  };
}

// A visible pointer for the video, since headless Chrome draws none.
async function pointAndClick(page, handle) {
  const box = await handle.boundingBox();
  const x = box.x + box.width / 2, y = box.y + box.height / 2;
  await page.evaluate(async (x, y) => {
    let p = document.getElementById("demo-pointer");
    if (!p) {
      p = document.createElement("div");
      p.id = "demo-pointer";
      p.innerHTML = '<svg width="28" height="28" viewBox="0 0 24 24"><path d="M4 2l16 10-7 1.5L9.5 21z" fill="#fff" stroke="#000" stroke-width="1.5" stroke-linejoin="round"/></svg>';
      Object.assign(p.style, { position: "fixed", left: "70%", top: "75%", zIndex: 99999, pointerEvents: "none", transition: "left 0.9s ease, top 0.9s ease" });
      document.body.appendChild(p);
      await new Promise((r) => setTimeout(r, 50));
    }
    p.style.left = x - 4 + "px";
    p.style.top = y - 2 + "px";
    await new Promise((r) => setTimeout(r, 1100));
  }, x, y);
  await handle.click();
  await sleep(600);
  await page.evaluate(() => document.getElementById("demo-pointer")?.remove());
}

async function shot(page, name) {
  await page.screenshot({ path: join(img, `${name}.png`) });
  console.log("shot", name);
}

setupHome();
const { child, url } = await launch();
const browser = await puppeteer.launch({ executablePath: "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", headless: true });
try {
  const page = await browser.newPage();
  await page.evaluateOnNewDocument(() => localStorage.setItem("ptyra.chat.hidden", "yes"));
  await page.setViewport({ width: 1600, height: 1000, deviceScaleFactor: 2 });
  await page.goto(url, { waitUntil: "networkidle0" });
  await sleep(2000);
  const [first] = await rpc("pane.list");
  await rpc("workspace.rename", { workspace: first.workspace, title: "acme" });
  await rpc("tab.rename", { tab: first.tab, title: "agents" });
  await rpc("pane.rename", { pane: first.id, title: "api" });
  await sleep(800);
  mkdirSync(img, { recursive: true });
  const stopRecording = video ? await record(page, join(root, "site/demo.mp4")) : null;
  await sleep(1000);
  await stageScene();
  await sleep(4500); // past the shell pane's purple "done" flash
  await shot(page, "panes");
  await sleep(1500);
  await page.keyboard.down("Meta");
  await page.keyboard.press("p");
  await page.keyboard.up("Meta");
  await sleep(800);
  await shot(page, "switcher");
  await sleep(1500);
  await page.keyboard.press("Escape");
  await sleep(800);
  // Answer the question the only way ptyra allows: a person clicking its button.
  const choices = await page.$$("[data-testid=ask-banner] button");
  if (choices.length) {
    await shot(page, "ask");
    await pointAndClick(page, choices[0]);
    await sleep(3500);
    await shot(page, "answered");
    // Copy the finished agent's reply from its pane header.
    const copy = await page.$(".copy-reply");
    if (!copy) throw new Error("no copy button on screen");
    await pointAndClick(page, copy);
    await sleep(2500);
  } else console.log("no ask banner on screen");
  await stopRecording?.();
  // On a phone: a new question, the navigator listing it, then the question in its pane.
  const infra = (await rpc("pane.list")).find((pane) => pane.title === "infra").id;
  await rpc("ask.open", {
    pane: infra,
    prompt: "Deploy the index to production?",
    choices: [{ label: "Yes", keys: "y\r" }, { label: "No", keys: "n\r" }],
  });
  await page.setViewport({ width: 390, height: 844, deviceScaleFactor: 3 });
  await sleep(1200);
  await page.click("button[title=Navigator]");
  await sleep(800);
  await shot(page, "phone-navigator");
  await page.evaluate((id) => {
    const row = [...document.querySelectorAll("[data-testid=navigator] button.pane")].find((b) => b.title.startsWith(id + " "));
    row?.click();
  }, infra);
  await sleep(1200);
  await shot(page, "phone");
} finally {
  await browser.close();
  child.kill();
  try { execFileSync("kill", [execFileSync("cat", [`${sock}.pid`]).toString().trim()]); } catch {}
}
