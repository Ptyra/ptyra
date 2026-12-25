# Release

A `v*` tag builds every package and publishes a GitHub release. Pushing the tag is the release: there is no draft step.

Store the private updater key in the GitHub Actions secret `TAURI_SIGNING_PRIVATE_KEY` and keep a secure backup. The signing password is empty. Losing the key means installed apps can no longer verify new updates. Users would need a manual install to trust a new key. Only the signing step of the publish job uses the secret, on a runner that builds nothing, so no build script can read it. A missing key fails the release. No package build needs the key.

Copies through 0.1.6 have no updater. Install a newer package manually once.

1. Set the version in `apps/desktop/src-tauri/tauri.conf.json`, `crates/*/Cargo.toml`, `apps/desktop/src-tauri/Cargo.toml`, and any changed `extensions/*/extension.json` with its row in `extensions/catalog.json`.
2. Run **Build and test** and **Windows desktop** from the Actions tab on `main`. Both must pass on every system. A private repository pays for these minutes. A public one does not.
3. Install the Windows package from that run on a real Windows 11 machine and connect it to WSL2.
4. Tag and push:

   ```sh
   git tag v0.1.6
   git push origin v0.1.6
   ```

5. Check the release has these files, plus one archive per extension and platform, and `SHA256SUMS`:
   - `ptyra-macos-arm64.dmg` and `ptyra-macos-x86_64.dmg`
   - `ptyra-linux-x86_64.deb`, `ptyra-linux-aarch64.deb`, and an `.AppImage` for each
   - `ptyra-windows-x86_64.msi`
   - `ptyra-macos-arm64.app.tar.gz` and `ptyra-macos-x86_64.app.tar.gz`
   - a matching `.sig` for each Mac update archive, AppImage and MSI
   - `latest.json` with the version, publication date, release notes link, signatures and versioned download URLs for all five targets
6. Install the `.dmg` from the release page on a Mac that never had ptyra. Install an extension from the Extensions page: that is the first real use of the catalog's links.

The Mac app is signed ad hoc and not notarized, so its first open needs Open Anyway. Notarizing needs an Apple Developer ID.
