# hello

A minimal ptyra service extension. It claims `hello.greet` and sets a pane label.

Build:

```sh
cargo build --release --manifest-path extensions/hello/Cargo.toml
```

Install from this directory while developing:

```sh
ptyra extension install --from extensions/hello
```
