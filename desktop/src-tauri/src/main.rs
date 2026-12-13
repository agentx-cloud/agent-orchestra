#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Desktop shell: spawns the `orchestra` core server (`orchestra serve`)
//! and loads its dashboard. The placeholder page in ../web polls the
//! server's /api/health and then redirects the webview to it, so this
//! shell also works if you start `orchestra serve` yourself instead.

use std::process::{Child, Command};
use std::sync::Mutex;
use tauri::Manager;

struct ServerChild(Mutex<Option<Child>>);

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let bin = std::env::var("ORCHESTRA_BIN").unwrap_or_else(|_| "orchestra".to_string());
            let project =
                std::env::var("ORCHESTRA_PROJECT").unwrap_or_else(|_| ".".to_string());
            match Command::new(&bin).args(["serve", "--project", &project]).spawn() {
                Ok(child) => {
                    app.manage(ServerChild(Mutex::new(Some(child))));
                }
                Err(e) => {
                    eprintln!(
                        "Could not start orchestra server ({}): {}. \
                         Put `orchestra` on PATH (cargo build --release, copy target/release/orchestra) \
                         or run `orchestra serve` yourself before opening this app.",
                        bin, e
                    );
                }
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Destroyed = event {
                if let Some(state) = window.try_state::<ServerChild>() {
                    if let Ok(mut guard) = state.0.lock() {
                        if let Some(mut child) = guard.take() {
                            let _ = child.kill();
                        }
                    }
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running Agent Orchestra desktop shell");
}
