//! Manyglass desktop: a native window around the local server and embedded UI.
//!
//! On Windows the window uses WebView2, on macOS WKWebView, and on Linux
//! WebKitGTK (through wry). The core engine, storage, UI, and HTTP API are the
//! same as the CLI. Data is stored in the OS app-data folder unless `--data`
//! is given.

use std::env;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use manyglass_core::{assets, spawn_local_server, AppState};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoop},
    window::WindowBuilder,
};
use wry::WebViewBuilder;

const TITLE: &str = "Manyglass";

const USAGE: &str = "\
manyglass-desktop - Manyglass as a desktop app

USAGE:
  manyglass-desktop [--data DIR] [--smoke]

OPTIONS:
  --data DIR    Data folder for the database and keys (default: OS app-data folder)
  --smoke       Self-test: open the window, check the UI and API in the webview, print
                a JSON line, and exit (0 = pass)
  -h, --help    Show this help
";

/// The folder for the database and keys: OS app-data folder, or $MANYGLASS_DATA.
fn app_data_dir() -> PathBuf {
    if let Some(dir) = env::var_os("MANYGLASS_DATA") {
        return PathBuf::from(dir);
    }
    let base = if cfg!(windows) {
        env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
    } else if cfg!(target_os = "macos") {
        env::var_os("HOME")
            .map(|home| {
                PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
            })
            .unwrap_or_else(|| PathBuf::from("."))
    } else {
        env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                env::var_os("HOME").map(|home| PathBuf::from(home).join(".local").join("share"))
            })
            .unwrap_or_else(|| PathBuf::from("."))
    };
    base.join("Manyglass")
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print!("{USAGE}");
        return Ok(());
    }
    let smoke = args.iter().any(|a| a == "--smoke");
    let data = flag(&args, "--data")
        .map(PathBuf::from)
        .unwrap_or_else(app_data_dir);
    std::fs::create_dir_all(&data)?;
    let state = AppState::new(&data, assets::EXAMPLE_SCENARIO, assets::web_assets())?;
    let base = spawn_local_server(state)?;
    eprintln!("Manyglass desktop: data {}, server {base}", data.display());

    let event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title(TITLE)
        .with_inner_size(LogicalSize::new(1280.0, 860.0))
        .with_min_inner_size(LogicalSize::new(900.0, 600.0))
        .build(&event_loop)?;

    let mut builder = WebViewBuilder::new().with_url(base.as_str());
    let done = Arc::new(AtomicBool::new(false));
    if smoke {
        builder = builder
            .with_initialization_script(SMOKE_SCRIPT)
            .with_ipc_handler({
                let done = Arc::clone(&done);
                move |request| {
                    let body = request.body().to_string();
                    println!("smoke {body}");
                    done.store(true, Ordering::SeqCst);
                    let ok = body.contains("\"page\":\"ok\"") && body.contains("\"api\":\"ok\"");
                    std::process::exit(if ok { 0 } else { 2 });
                }
            });
        let done = Arc::clone(&done);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(30));
            if !done.load(Ordering::SeqCst) {
                eprintln!("error: desktop smoke test timed out after 30 s");
                std::process::exit(1);
            }
        });
    }
    let _webview = builder.build(&window)?;

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        if let Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } = event
        {
            *control_flow = ControlFlow::Exit;
        }
    });
}

/// Runs in the webview for `--smoke`: checks the page, the API, and WebGPU,
/// then sends one JSON line to the Rust side with `window.ipc.postMessage`.
const SMOKE_SCRIPT: &str = r#"
(function () {
  async function report() {
    let page = "ok";
    try {
      if (document.title !== "Manyglass" || !document.getElementById("start-run")) page = "bad";
    } catch (e) { page = "error"; }
    let api = "error";
    try {
      const res = await fetch("/api/health");
      const data = await res.json();
      api = data && data.ok && data.name === "manyglass" ? "ok" : "bad";
    } catch (e) { api = "error"; }
    let local = "error";
    try {
      const res = await fetch("/api/local");
      local = res.ok ? "ok" : "bad";
    } catch (e) { local = "error"; }
    let webgpu = "missing";
    if (navigator.gpu) {
      try {
        const adapter = await navigator.gpu.requestAdapter();
        webgpu = adapter ? "adapter" : "no-adapter";
      } catch (e) { webgpu = "error"; }
    }
    window.ipc.postMessage(JSON.stringify({
      page, api, local, webgpu,
      title: document.title,
      ua: navigator.userAgent
    }));
  }
  if (document.readyState === "complete") report(); else window.addEventListener("load", report);
})();
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flag_reads_a_value() {
        let args = vec![
            "--data".to_string(),
            "C:/tmp/mg".to_string(),
            "--smoke".to_string(),
        ];
        assert_eq!(flag(&args, "--data").as_deref(), Some("C:/tmp/mg"));
        assert_eq!(flag(&args, "--port"), None);
    }

    #[test]
    fn app_data_dir_ends_with_the_app_name_or_uses_the_override() {
        if let Some(dir) = env::var_os("MANYGLASS_DATA") {
            assert_eq!(app_data_dir(), PathBuf::from(dir));
        } else {
            let dir = app_data_dir();
            assert!(dir.ends_with("Manyglass"), "{}", dir.display());
        }
    }
}
