# Release

A `v*` tag builds every package and publishes a GitHub release. Pushing the tag is the release: there is no draft step.

1. Set the version in `apps/desktop/src-tauri/tauri.conf.json`, `crates/*/Cargo.toml`, `apps/desktop/src-tauri/Cargo.toml`, and any changed `extensions/*/extension.json` with its row in `extensions/catalog.json`.
2. Run **Build and test** and **Windows desktop** from the Actions tab on `main`. Both must pass on every system. A private repository pays for these minutes. A public one does not.
3. Install the Windows package from that run on a real Windows 11 machine and connect it to WSL2.
4. Tag and push:

   ```sh
   git tag v0.1.0
   git push origin v0.1.0
   ```

5. Check the release has these files, plus one archive per extension and platform, and `SHA256SUMS`:
   - `ptyra-macos-arm64.dmg` and `ptyra-macos-x86_64.dmg`
   - `ptyra-linux-x86_64.deb`, `ptyra-linux-aarch64.deb`, and an `.AppImage` for each
   - the Windows `.msi`
6. Install the `.dmg` from the release page on a Mac that never had ptyra. Install an extension from the Extensions page: that is the first real use of the catalog's links.

The Mac app is signed ad hoc and not notarized, so its first open needs Open Anyway. Notarizing needs an Apple Developer ID.
