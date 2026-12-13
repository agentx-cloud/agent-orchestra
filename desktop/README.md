# Desktop shell (Tauri)

Rust desktop shell: on launch it spawns the core server
(`orchestra serve --project $ORCHESTRA_PROJECT`, binary from
`$ORCHESTRA_BIN` or `orchestra` on PATH), loads a placeholder page that
waits for the server's `/api/health`, then redirects the webview to the
same dashboard the browser UI uses (`http://127.0.0.1:8765`). On window
close it kills the server child it spawned.

## Build / run (on a machine with Rust + Tauri prerequisites)

Tauri needs platform webview libraries — see
<https://tauri.app/start/prerequisites/> for your OS (webkit2gtk on Linux,
WebView2 on Windows, Xcode CLT on macOS). Then:

```bash
# 1) build the core CLI and put it on PATH (the shell spawns it)
cargo build --release
cp target/release/orchestra ~/.local/bin/   # or any PATH dir

# 2) build/run the desktop shell
cd desktop/src-tauri
cargo build --locked   # dev binary: target/debug/agent-orchestra-desktop (Cargo.lock is committed)
# or, for a packaged app (after `cargo install tauri-cli`):
# cargo tauri build
```

## Status / honest limits

- This shell is a **scaffold**: it was not compiled in the environment
  where the core was developed (no Tauri crates downloaded there). First
  build on your machine may need small fixes for your Tauri/OS versions —
  it is intentionally tiny (single `main.rs`, no custom commands).
- `bundle.active: false` in `tauri.conf.json`: add icons
  (`cargo tauri icon`) and set `active: true` before distributing.
- Env vars: `ORCHESTRA_BIN` (core binary path/name), `ORCHESTRA_PROJECT`
  (project directory the server manages; default `.`).
- If the shell cannot start the server, the landing page tells the user
  to run `orchestra serve` manually — the dashboard is identical either way.
