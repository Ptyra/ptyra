# Scripting API

> Drive ptyra panes from scripts and agents over the control socket: run commands, read output, split panes, ask questions, and follow events.

Everything the desktop app does goes through one command bus, and scripts use the same bus. The control socket speaks [JSON-RPC 2.0](https://www.jsonrpc.org/specification), one JSON object per line. Anything that can open a Unix socket can drive ptyra: a shell script, Python, or a coding agent.

## Find the socket

| Where you are | Socket |
|---|---|
| Inside any ptyra pane | `$PTYRA_SOCKET` (already set) |
| The Mac app's server | `~/Library/Application Support/ptyra/ptyra.sock` |
| The Linux app's server | `$XDG_RUNTIME_DIR/ptyra/ptyra.sock` |
| A server you started with `ptyra` | The `control` path it printed |

The socket is readable only by your user. There is no network listener.

## Send a request

From a shell, `nc -U` is enough. This helper sends one request and prints the reply:

```sh
rpc() { printf '{"jsonrpc":"2.0","id":1,"method":"%s","params":%s}\n' "$1" "${2:-"{}"}" | nc -U -w 5 "$PTYRA_SOCKET"; echo; }
```

Outside a pane, point `PTYRA_SOCKET` at the server first:

```sh
export PTYRA_SOCKET="$HOME/Library/Application Support/ptyra/ptyra.sock"
rpc pane.list
```

```json
{"id":1,"jsonrpc":"2.0","result":[{"aborted":false,"agent":null,"cwd":"/Users/you/api","id":"p3","tab":"t2","tab_title":null,"tiles":{"dir":"right","groups":[["p3"]]},"title":null,"workspace":"w1"}]}
```

The same in Python, with only the standard library:

```python
import json, os, socket

def rpc(method, params=None):
    with socket.socket(socket.AF_UNIX) as s:
        s.connect(os.environ["PTYRA_SOCKET"])
        s.sendall(json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params or {}}).encode() + b"\n")
        reply = json.loads(s.makefile().readline())
    if "error" in reply:
        raise RuntimeError(reply["error"]["message"])
    return reply["result"]

for pane in rpc("pane.list"):
    print(pane["id"], pane["cwd"], pane["agent"])
```

## Run a command and wait for it

`block.run` types a command at a pane's prompt and presses Enter. With `wait`, the reply comes when the shell reports the command finished, with its exit code:

```sh
rpc block.run '{"pane":"p3","command":"npm test","wait":true,"timeout":60000}'
```

```json
{"id":1,"jsonrpc":"2.0","result":{"block":{"id":"7","command_typed":"npm test","cwd":"/Users/you/api","exit_code":0,"state":"finished","via":"api","principal":"api"},"ready":true,"until":"block"}}
```

Completion comes from the shell's own end-of-command marker, never from text on the screen. `timeout` is in milliseconds.

**Give the keyboard back.** A run takes the pane's input lease for scripts, and keeps it after the command ends, so nothing else types into the pane in the middle of your work. Release it when you are done. Until then, the next `block.run` on that pane returns `Busy`:

```sh
rpc input.release '{"pane":"p3"}'
```

```json
{"id":1,"jsonrpc":"2.0","result":{"lease":null}}
```

A script cannot run commands in its own pane, because that pane is busy running the script. Target another pane.

## Read the output

Get a finished command's output by block id. `tail` keeps the end when the output is long:

```sh
rpc block.get '{"id":"7","output":{"mode":"tail","max_bytes":4000}}'
```

```json
{"id":1,"jsonrpc":"2.0","result":{"id":"7","command_typed":"npm test","exit_code":0,"output":"\n> api@1.0.0 test\n> vitest run\n\n ✓ 41 tests passed\n","state":"finished"}}
```

Other ways to read:

```sh
rpc block.list '{"pane":"p3"}'                                    # recent commands in a pane
rpc pane.read '{"pane":"p3","target":"live","max_bytes":2000}'    # the screen as text
rpc pane.read '{"pane":"p3","target":"scrollback","raw_off":0,"max_bytes":20000}'   # raw output from a byte offset
```

`live` and block output are plain text with colors removed. `scrollback` is the raw terminal output, escape codes included, from byte `raw_off`.

## Wait for something

`pane.wait_for` returns when a condition holds, or when `timeout` (milliseconds) passes:

```sh
rpc pane.wait_for '{"pane":"p3","until":"prompt","timeout":30000}'       # back at a prompt
rpc pane.wait_for '{"pane":"p3","until":"regex","pattern":"listening on","timeout":30000}'
rpc pane.wait_for '{"pane":"p3","until":"idle_ms","idle_ms":2000,"timeout":30000}'   # 2 s of no output
```

```json
{"id":1,"jsonrpc":"2.0","result":{"ready":true,"until":"prompt"}}
```

Quiet output does not mean an agent is idle. Use agent reports for that.

## Create, split and close panes

```sh
rpc pane.split '{"pane":"p3","direction":"right"}'
```

```json
{"id":1,"jsonrpc":"2.0","result":{"direction":"right","id":"p4","layout":{"keyboard":"p3","panes":[...]}}}
```

`direction` is `right` or `below`. The new pane gets its own shell, so wait for its prompt with `pane.wait_for` before running commands in it. The keyboard stays where it was unless you pass `"focus": true`, so a script never moves your typing to another pane by surprise.

```sh
rpc pane.split '{"pane":"p3","direction":"below","worktree":{"branch":"fix-login"}}'   # in a new Git worktree
rpc pane.split '{"pane":"p3","direction":"below","worktree":{"branch":"fix-signup","base":"origin/main"}}'   # started from a fetched branch
rpc pane.create '{"cwd":"/Users/you/web"}'                                             # in the current tab
rpc pane.create '{"ssh":["-p","2222","dev@build-box"]}'                                # over ssh, with integration
rpc pane.rename '{"pane":"p4","title":"tests"}'
rpc pane.close '{"pane":"p4"}'
```

## Ask the human a question

A script or agent can put a question beside a pane with labeled choices. Each choice says which keys to type if it is picked:

```sh
rpc ask.open '{"pane":"p3","prompt":"Deploy to staging?","choices":[{"label":"Yes","keys":"y\r"},{"label":"No","keys":"n\r"}]}'
```

```json
{"id":1,"jsonrpc":"2.0","result":{"id":"1","prompt":"Deploy to staging?","state":"open"}}
```

The pane turns red and the desktop app shows the question with a button per choice. When the user clicks one, ptyra types exactly that choice's keys into the pane, once.

Only a person in a view can answer. Over the control socket, `ask.answer` always fails, so a script, or the agent that asked, cannot approve its own question:

```sh
rpc ask.answer '{"id":"1","choice":"Yes"}'
```

```json
{"error":{"code":-32000,"message":"Rejected"},"id":1,"jsonrpc":"2.0"}
```

While a question is open, `block.run` on that pane returns `Busy`. Check what is open with `rpc ask.list`.

## Follow events

`events.subscribe` returns a cursor. Call it again with `since` to get everything that happened after that cursor:

```sh
rpc events.subscribe '{"filter":"blocks"}'
```

```json
{"id":1,"jsonrpc":"2.0","result":{"cursor":12,"filter":"blocks","snapshot":[...]}}
```

```sh
rpc events.subscribe '{"filter":"blocks","since":12}'
```

```json
{"id":1,"jsonrpc":"2.0","result":{"cursor":15,"events":[{"id":14,"kind":"blocks","body":{"id":"8","command_typed":"ls /nope","exit_code":1,"state":"finished"}}],"filter":"blocks"}}
```

Filters are `blocks`, `occupants` (agent states), `asks`, `notifications`, `layout` and `extensions`. An extension with `agent_send` can also use `agents`. A small watcher in Python:

```python
import time
cursor = rpc("events.subscribe", {"filter": "blocks"})["cursor"]
while True:
    result = rpc("events.subscribe", {"filter": "blocks", "since": cursor})
    cursor = result["cursor"]
    for event in result["events"]:
        block = event["body"]
        if block["state"] == "finished" and block["exit_code"]:
            print(f"failed: {block['command_typed']} (exit {block['exit_code']})")
    time.sleep(1)
```

## Errors

| Error | Means |
|---|---|
| `Busy` | The pane cannot take input now: a command is running, a question is open, the lease is held, or a full-screen program owns the screen |
| `Rejected` | The request is not allowed or not valid, such as `ask.answer` over the socket or an unknown filter |
| `Invalid look` | `look.set` was given a bad color, an unknown prompt style, or a repeated prompt item |
| `UnknownPane` | No open pane has that id |

A refused request never writes anything to the pane.

## Method reference

| Method | Params | Does |
|---|---|---|
| `workspace.list` | | List workspaces |
| `workspace.create` | `name` | Add a workspace |
| `workspace.rename` | `workspace`, `title` | Rename a workspace |
| `tab.create` | `workspace?` | Add a tab |
| `tab.rename` | `tab`, `title` | Rename a tab |
| `pane.list` | | Every pane with its directory, title and agent state |
| `pane.create` | `cwd?`, `worktree?`, `ssh?`, `focus?` | Start a pane |
| `pane.split` | `pane`, `direction`, `cwd?`, `worktree?`, `ssh?`, `focus?` | Split a pane |
| `pane.close` | `pane` | Close a pane and end its shell |
| `pane.rename` | `pane`, `title` | Rename a pane |
| `pane.move` | `pane`, `tab`, `focus?` | Move a pane to another tab |
| `pane.zoom` | `pane` | Zoom or unzoom a pane |
| `pane.read` | `pane`, `target`, `max_bytes` | Read the screen, a block or scrollback as text |
| `pane.wait_for` | `pane`, `until`, `timeout` | Wait for a prompt, exit, block, regex or quiet period |
| `pane.send_keys` | `pane`, `keys` | Type keys into a running program. Needs the lease, and never types at a prompt |
| `input.acquire`, `input.release` | `pane` | Take or give back the pane's input lease |
| `block.run` | `pane`, `command`, `wait?`, `timeout?`, `idempotency_key?` | Run a command at the prompt |
| `block.get` | `id`, `output` | One command with its output |
| `block.list` | `pane?`, `workspace?`, `since?` | Recent commands |
| `block.rerun` | `id`, `pane?` | Run a past command again |
| `ask.open` | `pane?`, `prompt`, `choices?` | Put a question beside a pane |
| `ask.list` | | Open questions |
| `events.subscribe` | `filter`, `since?` | Read events after a cursor |
| `model.complete` | `prompt` or `chat` | Ask the configured model. The reply never reaches a pane |
| `guard.get`, `guard.set` | None for `get`; `client`, `token`, `guards` for `set` | Read or change [guardrails](agents.html#guardrails). Changes need a view's token. Coming in the next release. |
| `look.get` | | The saved terminal colors and prompt style |
| `look.set` | `client`, `token`, `look` | Save the look. Needs a view's token. A bad look is `Invalid look` and changes nothing |
| `pane.remote` | `pane`, `to`, `client`, `token` | Pick the [chat](telegram.html) a pane talks to: `telegram`, `slack/<team id>`, or `null` for off. Needs a view's token |
| `pane.reply` | `pane`, `client`, `token` | Return `{ text }` for the latest complete agent reply, or `NoReply`. Needs a view's token; other callers get `Rejected` |
| `agent.send` | `pane`, `text`, `to` | Give a pane's idle agent a message from the chat `to`, which must be the pane's chat. Only for an enabled extension with `"agent_send": true` in its manifest, on its own connection |
| `agent.decide` | `id`, `allow`, `to` | Answer Claude Code's permission question. Same rule as `agent.send` |

An `idempotency_key` makes a retried `block.run` safe: the same key returns the first run's block and types nothing again.

## Copy an agent's reply

The `view.frame` tree carries `reply: true` only while the pane holds a reply. It omits the field otherwise. A change wakes the frame and changes its version. Neither the tree nor `pane.list` carries the text. Call `pane.reply` with an attached view's client id and token to read it.

The hook's `agent.event` reply proves its pane with `PTYRA_REPORT`. The server keeps up to 200,000 characters whole in memory, including when chat is off. A longer reply drops the previous one and keeps nothing. Empty replies change nothing. Agent exit, process exit and pane close drop the reply. Copying adds no event and saves no text. Chat events still take at most 12,000 characters, and a pane with chat off emits none and returns a null id.
