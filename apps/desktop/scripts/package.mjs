import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { fileURLToPath } from "node:url";

const cli = fileURLToPath(new URL("../node_modules/@tauri-apps/cli/tauri.js", import.meta.url));
const args = [cli, "build"];
const bundle = {};
if (process.env.TAURI_SIGNING_PRIVATE_KEY?.trim()) bundle.createUpdaterArtifacts = true;
if (process.platform === "win32") {
  const resources = {};
  for (const arch of ["x86_64", "aarch64"]) {
    const file = `ptyra-linux-${arch}.deb`;
    if (existsSync(`src-tauri/binaries/${file}`)) {
      resources[`binaries/${file}`] = file;
    } else if (process.env.GITHUB_ACTIONS === "true") {
      throw new Error(`Missing WSL package: ${file}`);
    }
  }
  if (Object.keys(resources).length) bundle.resources = resources;
}
if (Object.keys(bundle).length) args.push("--config", JSON.stringify({ bundle }));
execFileSync(process.execPath, args, {
  env: { ...process.env, CI: "true", PTYRA_PROFILE: "release" },
  stdio: "inherit",
});
