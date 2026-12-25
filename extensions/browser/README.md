# browser

The ptyra browser terminal. One Rust binary serves the web UI and holds the view sockets. It needs no Node.js.

Build the web UI, then this crate:

```sh
npm --prefix web run build
cargo build --release --manifest-path extensions/browser/Cargo.toml
```

To install that local build, copy the web files beside it first:

```sh
rsync -a --delete web/dist/ extensions/browser/ui/
ptyra extension install --from extensions/browser
```

The archive includes `ui/` with the built web files. Start it from the Extensions page, or:

```sh
ptyra extension run browser
```
