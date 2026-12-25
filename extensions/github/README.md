# GitHub for Ptyra

Install GitHub CLI on the server machine and run `gh auth login` for github.com. For Windows, run it inside the WSL distribution that hosts Ptyra.

Install **github** from Extensions. For an unreleased build, run the following from the repository root in a terminal outside Ptyra.

```sh
ptyra extension install --from extensions/github
```

The service reads the current branch and GitHub fetch remote in each local pane, preferring origin. It groups branches by repository and uses the signed-in CLI to read open pull requests once a minute and when panes change. Repository and branch names go to GitHub. Terminal input, output, and file contents stay local, except the commits you push and the title and description you submit.

## Actions

While it runs, each local pane has a GitHub button for its branch. A person can create a pull request, merge one that is ready, read failed checks and hand them to an agent, or start an issue in a new worktree pane.

These are the `github.*` methods in `extension.json`. All are `view_methods`, so the server forwards them only from a person's view, never from a program in a pane. Create pushes the exact commit the dialog showed, without force, and runs the repository's own Git hooks. Merge passes `--match-head-commit`. Neither overrides a branch rule. A fork's pull requests are not supported.

## Alerts

**Open** launches the pull request in the server machine's browser. **Dismiss** clears the alert. Neither choice sends terminal input. An open alert does not block typing or agents in that pane. The extension remembers answered alerts across reloads and updates. Disable it in Extensions to stop polling and clear its labels and open asks.
