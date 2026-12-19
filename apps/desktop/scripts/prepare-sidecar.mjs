import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, "../../..");
const profile = process.env.PTYRA_PROFILE === "release" ? "release" : "debug";
const env = {
  ...process.env,
  GHOSTTY_VT_DIR: process.env.GHOSTTY_VT_DIR ?? join(root, "vendor/libghostty-vt/install"),
};

execFileSync("cargo", ["build", "-p", "ptyra", ...(profile === "release" ? ["--release"] : [])], {
  cwd: root,
  env,
  stdio: "inherit",
});

const host = execFileSync("rustc", ["-vV"], { encoding: "utf8" })
  .split("\n")
  .find((line) => line.startsWith("host: "))
  ?.slice(6)
  .trim();
if (!host) {
  throw new Error("rustc host triple missing");
}

const destDir = join(root, "apps/desktop/src-tauri/binaries");
mkdirSync(destDir, { recursive: true });
const src = join(root, "target", profile, "ptyra");
const dest = join(destDir, `ptyra-${host}`);
copyFileSync(src, dest);
console.log(`sidecar ${dest}`);
