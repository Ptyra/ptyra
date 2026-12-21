# browser

The ptyra browser terminal. One Rust binary serves the web UI and holds the view sockets. It needs no Node.js.

Build the web UI, then this crate:

```sh
npm --prefix web run build
cargo build --release --manifest-path extensions/browser/Cargo.toml
```

The archive includes `ui/` with the built web files. Start it from the Extensions page, or:

```sh
ptyra extension run browser
```
