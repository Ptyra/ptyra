# GitHub for Ptyra

Install GitHub CLI on the server machine and run `gh auth login` for github.com. For Windows, run it inside the WSL distribution that hosts Ptyra.

Install **github** from Extensions. For an unreleased build, run the following from the repository root in a terminal outside Ptyra.

```sh
ptyra extension install --from extensions/github
```

The service reads the current branch and GitHub fetch remote in each local pane, preferring origin. It groups branches by repository and uses the signed-in CLI to read open pull requests once a minute and when panes change. Repository and branch names go to GitHub. Terminal input, output, and file contents stay local.

**Open** launches the pull request in the server machine's browser. **Dismiss** clears the alert. Neither choice sends terminal input. An open alert does not block typing or agents in that pane. The extension remembers answered alerts across reloads and updates. Disable it in Extensions to stop polling and clear its labels and open asks.
