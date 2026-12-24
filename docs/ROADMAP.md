# Roadmap

Milestones are intentionally small. Each one ends with working software, tests, and a merged pull request.

## M0 — Repository foundation
- [x] Name, identity, license
- [x] README, architecture, roadmap, decisions
- [x] Contribution, security, and conduct docs
- [x] GitHub workflow docs, issue and PR templates
- [x] CI, Dependabot, labels, milestones

## M1 — Core engine (Rust)
- [x] Workspace: `manyglass-core` + `manyglass` binary
- [x] Scenario, graph, agent, and feed data types
- [x] Compact SQLite store with export and delete
- [x] Deterministic round loop with scripted test backend
- [x] CLI: `run`, `show`, `list`, `export`, `delete`, `stats`
- [x] Binary and data size checks in CI

## M2 — Real models
- [x] BYOK provider registry with presets and model listing
- [x] OpenAI-compatible, Anthropic, and Google backends (CLI)
- [x] Browser WebGPU worker (WebLLM) + local web UI
- [x] Real end-to-end run with a small model, no mock data (Qwen2.5-0.5B via llama.cpp, CLI path)
- [x] Live run view: rounds and progress
- [x] Stronger crowd dynamics (bounded confidence, feed ranking, lenient parsing) after research review
- [x] Live check of the browser WebGPU worker in a real browser (SmolLM2-360M twice; 1B stalled on the integrated GPU, retest open)
- [x] Run view: feed posts and agent cards
- [x] Damp model deltas and self-consistency for small models (code + tests; real-model re-measure open)

## M3 — Many runs and readout
- [x] Run the same scenario N times with different seeds
- [x] Outcome distribution, timelines, swing groups
- [x] Report with quotes, probabilities, and confidence note
- [x] Outcome distribution and multi-run reports in the web UI
- [x] Counterfactual fork: inject an event, compare timelines
- [x] Chat with any agent

## M4 — Scoring page
- [x] Import dated events with known outcomes
- [x] Score crowd runs vs single big agent vs base rate
- [x] Brier score, calibration, cost per run, time per run
- [x] Public results page in the UI

## M5 — Desktop and local models
- [x] Desktop pivot evaluation and decision record (`docs/research/desktop-pivot.md`, decision 0006)
- [x] Hardened Google Gemini backend: header auth, multi-part/thought parsing, structured output, 429/5xx retries
- [x] Local model backend: Ollama, llama.cpp, and LM Studio over loopback OpenAI-compatible endpoints (CLI, server, UI)
- [x] Desktop shell (`desktop/`, tao + wry): native window, ephemeral local server, app-data folder, `--smoke` self-test
- [x] Desktop CI (Windows build/tests/size, Linux WebKitGTK check) and release-build workflow (Windows, Linux, macOS)
- [x] Release workflow verified: all three OS builds attach binaries to a draft GitHub Release (run 51617404448); the downloaded Windows CLI and desktop `--smoke` pass. A `v*` tag publish and running the macOS/Linux binaries are still open
- [x] Live checks with Gemini 3.5 Flash-Lite (run, chat, fork, score), Ollama qwen2.5:0.5b, and the desktop `--smoke`
- [x] Google thinking-model output headroom (512 extra tokens, `thinkingLevel: LOW` for non-lite Gemini 3; verified with gemini-3.5-flash: complete reply in 45 s. gemini-3.8-flash stayed HTTP 503 high demand)

## Later (not committed)
- Mobile apps (Tauri 2 wrapper around the same UI and API)
- Installers, code signing, and auto-update for the desktop app
- In-app model manager (download a local runtime and model)
- WebLLM inside the desktop webview (WebGPU adapter is present on Windows)
- Extra languages
- Domain packs (PR, policy, product launches)
