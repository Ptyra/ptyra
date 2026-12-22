# Security

Ptyra runs your shells, so a flaw in it can be a flaw in everything they reach.

Report a vulnerability privately with **Report a vulnerability** on the repository's [Security tab](https://github.com/Ptyra/ptyra/security). Please do not open a public issue for it. Fixes go into the latest release.

Useful to know when you look:

- The control and grid sockets are mode 0600. Any process of the same user can connect to them.
- Answering a question needs a view, and a process inside a pane cannot attach one. A same-user process outside the pane tree can.
- The browser terminal's link holds its key. Anyone with the link who can reach the address has your shell.
- An extension runs as you. Installing one from the catalog checks its SHA-256.
