# window

The native macOS window. The server never starts it. `ptyra window` runs this binary when the extension is installed.

```sh
cargo build --release --manifest-path extensions/window/Cargo.toml
ptyra extension install --from extensions/window
ptyra window
```
