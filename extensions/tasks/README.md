# tasks

The ptyra task board. It serves `task.create`, `task.list`, and `task.move`, and keeps `{state}/tasks.json` in the same format as before the move.

```sh
cargo build --release --manifest-path extensions/tasks/Cargo.toml
ptyra extension install --from extensions/tasks
```
