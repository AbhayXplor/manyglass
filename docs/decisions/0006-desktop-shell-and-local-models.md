# 0006 — Desktop shell first, local runtimes over embedded inference

- **Status:** accepted
- **Date:** 2026-12-24

## Context

V1 serves an embedded web UI from the CLI and runs small crowd models in a browser tab through WebGPU (WebLLM). The next direction is a downloadable desktop application in Rust that (a) removes the browser dependency, (b) lets people run small local models or connect to larger ones, and (c) can later reach other operating systems and devices. The evaluation is in [docs/research/desktop-pivot.md](../research/desktop-pivot.md).

## Decision

- **Keep one core and one UI.** `manyglass-core` plus the embedded `web/` UI stay the source of truth for the CLI server, the browser UI, and the desktop app. No native GUI rewrite (egui/iced/Slint) now.
- **Add a thin native shell now.** A standalone crate `desktop/` (`tao` + `wry`) opens the OS webview on the same local API started on an ephemeral `127.0.0.1` port. Windows uses WebView2, macOS WKWebView, Linux WebKitGTK. Data defaults to the OS app-data folder.
- **Make local runtimes first-class.** Local models run through loopback OpenAI-compatible endpoints: Ollama (11434), llama.cpp server (8080), LM Studio (1234). Auto-detect, list models, no API key, loopback only. Do not link llama.cpp/Candle/mistral.rs into the main binary or shell at this stage.
- **Keep BYOK cloud providers for larger models**, and keep the browser UI/worker as a second front end. WebGPU/WebLLM in the desktop webview is opportunistic (verified adapter in WebView2 on Windows); it is not assumed on macOS/Linux webviews.
- **Mobile is a later step.** Tauri 2 can wrap the same UI/API for Android/iOS, or the core can serve the UI headlessly. Revisit packaging (installers, signing, auto-update) when there are real users.

## Consequences

- Users get two launch paths (`manyglass serve` + browser, or `manyglass-desktop`), both sharing one core and UI, so behavior cannot drift far. The desktop crate is excluded from the main workspace and has its own CI job.
- The install stays small; models and runtimes stay outside the binary. Local model quality is the user's choice of runtime + model.
- We avoid a C/C++/CMake build dependency, which would complicate Windows and CI builds today.
- Known gaps: no installer/auto-update; WebLLM inside the desktop window untested; macOS/Linux webviews untested on hardware; no in-app model manager; weak small models (0.5B) still need a bigger model for chat, reports, and big-agent scoring.
