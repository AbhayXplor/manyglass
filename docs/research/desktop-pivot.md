# Desktop pivot evaluation (V2)

Question: should Manyglass move from "Rust binary + browser tab" to a downloadable desktop application written in Rust, so people can run small local models or connect to larger models without depending on a browser, and so the same app can later reach other operating systems and devices?

This note records the options we compared, the evidence we gathered, the choice, and what is still unverified. The decision is in [decisions/0006-desktop-shell-and-local-models.md](../decisions/0006-desktop-shell-and-local-models.md).

## What we started from

- Rust core + CLI (`manyglass`) embeds the web UI and serves it on `127.0.0.1:8787`.
- Local crowd models run in the browser tab through WebLLM on WebGPU (Chrome/Edge).
- Cloud models use BYOK keys; a local OpenAI-compatible endpoint was possible through `--backend openai`, but had no detection, no keyless mode, and no UI.
- Working: multi-seed reports, fork, chat, scoring, 83 tests, release binary 3.4 MB.

## Why a browser dependency is a problem

1. **Local models need WebGPU in a browser tab.** That works in Chrome/Edge on Windows (we measured it: SmolLM2-360M on an integrated Intel GPU), but the tab must stay open, the model is cached per browser, and the 1B model stalled on the test GPU.
2. **No desktop affordance.** Users must run a server command and open the right URL. Data lives in `./data` relative to the working directory, not an app folder.
3. **Local runtimes are second-class.** Most people who run small local models already have Ollama, LM Studio, or llama.cpp; Manyglass could not see them from the UI.
4. **Weak GPUs have no fallback inside the app.** Browser WebGPU is the only bundled local path.

## Options compared

| Option | How local models run | Reuse of current code | Install size | Platforms | Effort / risk | Verdict |
|---|---|---|---|---|---|---|
| A. Stay browser-only | Browser WebGPU (WebLLM) | All | 3.4 MB binary | Any browser with WebGPU | None | Rejected: still a browser app, no desktop feel, no local runtime support |
| B. Full Tauri 2 packaging (CLI, IPC, mobile) | WebView + sidecar runtime | UI and core reused; calls move from HTTP to Tauri IPC eventually | Small shell (Tauri quotes <600 KB for a minimal app) + runtime | Windows, macOS, Linux, Android, iOS | Medium: new toolchain, mobile project setup, still needs a local inference runtime | Deferred: good path for mobile later; not needed to remove the browser tab now |
| C. Native Rust GUI rewrite (egui, iced, Slint, Dioxus) | Sidecar runtime | Core only; UI rewritten | Medium | Desktop (egui also Android; Slint Android) | High: rewrite 850+ lines of UI, lose markdown report rendering and tables; does not solve inference | Rejected for now |
| D. Thin native shell (tao + wry) around the embedded UI + local runtime backend | Ollama / llama.cpp / LM Studio over loopback, no key; WebGPU still available where the webview supports it | All: same core, same UI, same HTTP API | Small shell + optional runtimes/models outside the install | Windows, macOS, Linux | Low: separate crate, no IPC rewrite, no C++ build step | **Chosen** |

### Research notes behind the table

- **Tauri 2** is the standard Rust desktop/mobile shell (latest stable researched: 2.13.1, December 2026). It uses the OS webview: WebView2 (Chromium) on Windows, WKWebView on macOS, WebKitGTK on Linux, and Android System WebView / WKWebView on mobile. A minimal app is quoted under 600 KB because it does not bundle a browser. Sources: <https://github.com/tauri-apps/tauri/releases>, <https://v2.tauri.app/start>, <https://tauri.app/reference/webview-versions>, <https://v2.tauri.app/concept/process-model>.
- **WebGPU inside webviews is uneven.** WebView2 is Chromium-based, so WebGPU is plausible on Windows (and we verified an adapter is present in the desktop window there). Safari 26 shipped WebGPU, but WKWebView exposure was reported missing in a WebKit bug; WebKitGTK WebGPU is tracked and not confirmed for Linux. So WebLLM cannot be the only desktop local-model path. Sources: <https://webkit.org/blog/17333/webkit-features-in-safari-26-0/>, <https://bugs.webkit.org/show_bug.cgi?id=284621>, <https://bugs.webkit.org/show_bug.cgi?id=257694>, <https://webllm.mlc.ai/docs/user/get_started.html>.
- **The shell can be thinner than full Tauri.** `tao` + `wry` are the window and webview crates Tauri itself builds on. Using them directly keeps one standalone Rust crate, avoids the Tauri CLI and JS IPC bridge, and keeps the existing HTTP API and UI unchanged. Tauri's IPC/plugin layer becomes useful when we add mobile packaging or native menus/dialogs. Sources: <https://github.com/tao-rs/tao>, <https://github.com/tauri-apps/wry>.
- **Native GUI toolkits would mean a rewrite.** egui/eframe (mature; Android target; `egui_kittest` for UI tests), iced (desktop/web; mobile not official), Slint 1.19 (Android; iOS Rust-only), Dioxus 0.7 (WebView renderers, React-like). None reuses the HTML/CSS/markdown UI, and none changes the inference story. Sources: <https://github.com/emilk/egui>, <https://github.com/iced-rs/iced>, <https://github.com/slint-ui/slint>, <https://dioxuslabs.com/learn/0.7/guides/platforms/desktop>.
- **Embedded inference in Rust is costly to build and ship.**
  - `llama-cpp-2` / `llama-cpp-sys-4` wrap llama.cpp through native C/C++ builds; Windows MSVC is supported upstream, but it needs a C++ toolchain and is not a cargo-only build. Vulkan needs the SDK. This machine has no CMake or `cl` on PATH, so a native llama.cpp crate would also break the simple CI build. Sources: <https://crates.io/crates/llama-cpp-sys-4>, <https://github.com/ggml-org/llama.cpp/blob/master/docs/build.md>.
  - `mistral.rs` (CPU default; Metal/CUDA; Vulkan experimental) and `candle` (CPU/CUDA/Metal; model glue is ours) are real options, but they add a large build surface for the same result a local runtime already gives the user. Sources: <https://docs.mistralrs.dev/reference/hardware-support>, <https://github.com/huggingface/candle>.
  - `wgpu` is a graphics API, not an inference runtime; kernels, formats, and memory management would be our job.
  - **Local runtimes as a sidecar** keep inference behind an OpenAI-compatible HTTP API. Ollama, LM Studio, and `llama-server` all expose `/v1/models` and `/v1/chat/completions` on localhost. Model files (hundreds of MB per small Q4 model) stay outside the app, and the app stays small. Sources: <https://docs.ollama.com/api/openai-compatibility>, <https://lmstudio.ai/docs/developer/openai-compat>, <https://github.com/ggml-org/llama.cpp/tree/master/tools/server>.
  - Similar projects mix the same pieces: Tauri v2 + Rust server + `llama-server` or `llama-cpp-2` (XandSuite), Tauri 2 + bundled llama.cpp (GGUF Desktop), Tauri + Candle (Oxide Lab). These are maintainer descriptions, not independent audits. Sources: <https://github.com/XandAI-project/XandSuite>, <https://github.com/gguf-org/gguf-desktop>, <https://github.com/oxide-lab/Oxide-Lab>.
- **Model size dominates any install.** A 0.5B Q4 model is roughly 0.4–0.5 GB and a 1B Q4 model roughly 0.7–0.8 GB. Even an ideal inference link would not make "models inside the 20 MB budget" realistic. Sources: <https://ebungo.orem.in/essay-local-inference-bench-2026-09-17.html>.

## What we built

1. **Desktop shell** (`desktop/`, crate `manyglass-desktop`, `tao` 0.38 + `wry` 0.58):
   - Starts the existing local API on an ephemeral `127.0.0.1` port and shows the embedded UI in the OS webview.
   - Data defaults to the OS app-data folder (`%LOCALAPPDATA%/Manyglass`, `~/Library/Application Support/Manyglass`, `$XDG_DATA_HOME/Manyglass`), not `./data`.
   - `--smoke` opens the window, checks the page title and start button, `/api/health`, `/api/local`, and whether `navigator.gpu.requestAdapter()` returns an adapter; prints one JSON line; exits 0 on pass.
   - Shared assets moved to `manyglass_core::assets`; `spawn_local_server` binds the ephemeral port.
   - CI: Windows (fmt, clippy, tests, release build, 20 MB budget) and Linux WebKitGTK check. Release workflow builds CLI + desktop for Windows, Linux, and macOS on tags or manual runs.
2. **Local model backend** (`crates/manyglass-core/src/local.rs`):
   - Probes Ollama (`127.0.0.1:11434`), llama.cpp server (`8080`), and LM Studio (`1234`) in parallel; lists models via `/v1/models`; requires no API key and sends no `Authorization` header.
   - CLI `--backend local [--model NAME] [--base-url URL]`; server `backend: "local"` and `GET /api/local`; Run tab picker with Refresh, and the same backend is used by chat and scoring.
   - Loopback URLs only. Remote OpenAI-compatible servers remain the job of `--backend openai`.
3. **Gemini hardening** (needed to test with a real cloud model): key in the `x-goog-api-key` header, multi-part/thought-safe parsing, structured JSON output via `responseFormat`, and retries on 429/5xx using `Retry-After` or Google `RetryInfo`.

## Evidence from this cycle

| Check | Result |
|---|---|
| Desktop `--smoke` on Windows 11 (WebView2, Edge 159 UA) | exit 0: `{"page":"ok","api":"ok","local":"ok","webgpu":"adapter","title":"Manyglass"}` |
| Desktop data folder | `manyglass.db` created in the data folder passed to `--data` |
| Local backend with Ollama + `qwen2.5:0.5b` (2 rounds, 12 agents) | exit 0 in 13 s; 20 turns, 15% ignore, every engaged turn changed a view; text echoes the scenario (weak 0.5B model) |
| Gemini 3.5 Flash-Lite crowd run (2 rounds, 12 agents) | exit 0; 20 posts; mean view 46.6; "Mixed and divided"; coherent replies |

Full numbers and limits are in [v2-live-checks.md](v2-live-checks.md).

## What this does not solve yet

- **Installers and auto-update.** The release workflow uploads plain binaries, not MSI/DMG/AppImage packages.
- **Desktop WebLLM.** WebGPU exists in WebView2, but WebLLM inside the desktop window was not run. On Linux/macOS webviews WebGPU is unverified, so local models there rely on a local runtime.
- **Mobile.** Not started. Tauri 2 mobile (or serving the UI from a headless core) is the planned path; it reuses the UI and API.
- **Weak local models.** A 0.5B model is fast but poor at free text. For chat, reports, and big-agent scoring, use a larger local model or a cloud model with BYOK.
- **Windows build tooling for native inference.** Not bundled and not required; users install Ollama/LM Studio/llama.cpp themselves for now. A one-click "download runtime + model" helper is a later feature.
