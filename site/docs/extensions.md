# Extensions

> Install, enable, disable, reload, and remove ptyra extensions from the Extensions page, and write a small service extension of your own.

An extension is a separate program. It talks to the server only through the command bus. The desktop app and the browser terminal both have an Extensions page, opened from the puzzle-piece button beside Settings.

## Optional features

Install the extension that provides what you use from the Extensions page. From a source checkout, run `target/release/ptyra extension install --from extensions/tasks` outside ptyra. Substitute the directory name from the table for `tasks`.

| Directory | What it provides |
| --- | --- |
| `browser` | Your panes in a browser, on this computer or [on your phone](desktop-app.html#use-ptyra-from-your-phone) |
| `tasks` | The task board and `task.create`, `task.list`, and `task.move` |
| `subagents` | The sidebar and `subagent.register`, `subagent.report`, and `subagent.list` |
| `telemetry` | `telemetry.opt` for a stored account. Only opted-in submit and ask events are recorded. |
| `window` | The native macOS view opened with `ptyra window` |
| `github` | Pull request labels and alerts on panes, and a dialog to [create, merge, fix and start work](desktop-app.html#github-from-a-pane). Needs the signed-in GitHub CLI. |
| `telegram` | [Message your agents from your phone](telegram.html), get their replies, and answer Claude Code's permission questions |
| `slack` | [The same from a private Slack chat](slack.html), in one or more workspaces |
| `hello` | A small example to start your own from |

`telegram` and `slack` are not in the 0.1.6 download. They come with the next release.

Existing boards, telemetry consent and telemetry logs stay in the server state directory. Installing the corresponding extension reuses them. While a service is unavailable its methods return `Unavailable`.

## Use the Extensions page

Each row shows the name, version, description, kind, and state: `not installed`, `disabled`, `starting`, `running`, `crashed`, or `update available`. The buttons that apply are Install, Uninstall, Enable, Disable, Reload, and Update. A change takes effect at once. You do not restart the server or the app.

Click a row to see the methods it has claimed and the tail of its log. A view extension that is enabled has Open in the desktop app. For the browser terminal that shows the private link.

Disabling the extension that serves the current page, such as the browser terminal from inside it, asks first because the page will disconnect.

On a phone the page is a full-screen list.

Only a person at a view can change extensions. The `ptyra extension` commands attach as a view, so they work from a terminal outside ptyra and are refused inside a pane.

From a source checkout, `ptyra` is not on your PATH. Use the built binary:

```sh
target/release/ptyra extension list
```

The Mac app binary is `target/release/bundle/macos/ptyra.app/Contents/MacOS/ptyra`. After you link `ptyra` onto your PATH, the same commands work as `ptyra extension ...`.

```sh
ptyra extension list
ptyra extension install hello
ptyra extension disable hello
ptyra extension enable hello
ptyra extension reload hello
ptyra extension uninstall hello
```

To install from a source checkout instead of a release, use `--from`. It builds the extension first:

```sh
target/release/ptyra extension install --from extensions/hello
```

## Write a service extension

`extensions/hello` is the smallest service extension. Its manifest is `extension.json`:

```json
{
  "name": "hello",
  "version": "0.1.0",
  "description": "A minimal service extension that greets and labels a pane.",
  "kind": "service",
  "run": ["./hello"],
  "methods": ["hello.greet"],
  "platforms": ["macos-aarch64", "macos-x86_64", "linux-aarch64", "linux-x86_64"],
  "build": ["cargo", "build", "--release"]
}
```

The server starts a service extension with fd 3 as its control connection (`PTYRA_EXTENSION_FD=3`). The process does not get `PTYRA_STATE` or the attach secret. It claims methods with `extension.register`, then answers `extension_call` messages.

After install, wait until `ptyra extension list` shows `hello` as `running`, then this call returns a greeting:

```sh
rpc() { printf '{"jsonrpc":"2.0","id":1,"method":"%s","params":%s}\n' "$1" "${2:-"{}"}" | nc -U -w 5 "$PTYRA_SOCKET"; echo; }
rpc hello.greet '{"name":"ptyra"}'
```

The hello extension also sets a pane label. The tile header and the navigator show it after the pane's state. A label never writes to a PTY.

To keep a method for people only, list it under `view_methods` in the manifest as well as under `methods`. ptyra then forwards a call only when it carries a view's `client` and `token`, removes both first, and waits up to 60 seconds for the reply instead of 5. An agent in a pane gets `Rejected`.

With `"agent_send": true` in its manifest, an extension may message the agents in panes where a person picked one of its chats. A chat is the extension's name, or that name with a part of its own after a slash, such as `slack/T0123`. It subscribes to the `agents` events for replies, questions and alerts, whose `to` is the chat each one is for, sends with `agent.send`, and answers a question with `agent.decide`. A refused `agent.send` types nothing and names the reason: `Off`, `NoAgent`, `Busy`, `Asking`, `Typing`, `Held` or `Text`.

A view extension, such as `extensions/browser`, is never started by the server. The desktop app or `ptyra extension run browser` starts it. It registers with the attach secret.

## Catalog

`extensions/catalog.json` lists each extension per platform with an archive URL and SHA-256. `extension.install` downloads that archive, checks the hash, and installs it complete or not at all. `PTYRA_EXTENSIONS_URL` can point at a local archive base for tests and mirrors. The hash check still applies.
