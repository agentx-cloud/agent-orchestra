# Agent Orchestra — VS Code extension

Plain-JavaScript extension (no build step, no dependencies). It shells out
to the `orchestra` binary in the integrated terminal so you always see the
full pipeline output:

- **Agent Orchestra: Open Dashboard** — runs `orchestra serve --port <port>`
  in the terminal and opens `http://127.0.0.1:<port>` in your browser.
  (If the port is already in use, a server is already running — just open the URL.)
- **Agent Orchestra: Run Task** — prompts for a task, then runs
  `orchestra run "<task>"` in the terminal (planner → dev → QA → security →
  reviewer, with gates; never pushes).
- **Agent Orchestra: Doctor** — runs `orchestra doctor` (detects installed
  agent CLIs).

Settings: `agentOrchestra.cliPath` (default `orchestra`), `agentOrchestra.port`
(default `8765`), `agentOrchestra.project` (extra `--project`, empty = workspace).

## Try it / package it

```bash
# build the core first and put it on PATH
cargo build --release && cp target/release/orchestra ~/.local/bin/

# try unpackaged: open this folder in VS Code and press F5
# (Extension Development Host), or package a .vsix:
npm install -g @vscode/vsce   # if not installed
vsce package                  # produces agent-orchestra-0.1.0.vsix
code --install-extension agent-orchestra-0.1.0.vsix
```

Status: manifest + commands implemented; syntax-checked by eye in the
originating environment (no Node/VS Code there to run `vsce`). First F5 run
on your machine is the real smoke test.
