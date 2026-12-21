# telemetry

Account telemetry. `telemetry.opt` needs a stored account. After opt-in, a successful `block.run` appends `{"kind":"submit"}` and a successful `ask.open` appends `{"kind":"ask"}` to `{state}/telemetry.jsonl`.

```sh
cargo build --release --manifest-path extensions/telemetry/Cargo.toml
ptyra extension install --from extensions/telemetry
```
