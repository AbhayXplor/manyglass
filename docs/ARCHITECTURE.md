# Architecture

This document describes what Manyglass is made of and why. Design records for individual decisions live in [decisions/](decisions/).

## 1. Goals and constraints

| Goal | Constraint it creates |
|---|---|
| Small install | Rust binary only. No Docker, no Python, no Node server, no database server. Put a size budget on the binary and the data dir. |
| Local first | Basic runs work offline after the model is cached. Cloud is optional (BYOK). |
| Many rounds, fast | Short prompts, short outputs, compact state. The engine never sends whole histories to a model. |
| Honest output | The same scenario can run with many seeds. Results are aggregated into ranges and probabilities. |
| Real models | No mock data. Tests may use a scripted backend, but every shipped path calls a real model. |
| Inspectable | Runs are stored in one local file. Every agent action is logged with its reason. |
| Desktop app | A native window around the same UI and API. No browser tab for normal use. The webview is OS-provided; models and runtimes stay outside the install. |

## 2. System overview

```
+--------------------------------------------------------------+
|  Front ends                                                  |
|  - Desktop shell (desktop/, tao + wry): native window        |
|  - Browser (optional): same UI on http://127.0.0.1:8787      |
|  - WebGPU worker: small models via WebLLM (browser only)     |
+----------------------------+---------------------------------+
                             | HTTP on 127.0.0.1 (ephemeral or 8787)
+----------------------------v---------------------------------+
|  manyglass (Rust core + CLI)                                 |
|  - CLI: run, fork, chat, score, serve, export, delete        |
|  - local HTTP API and embedded UI host (core::assets)        |
|  - manyglass-core: engine, store, providers, local runtimes  |
+-----------+----------------------+---------------------------+
            |                      |
   +--------v-------+     +--------v---------------------------+
   | SQLite file    |     | Model backends                     |
   | data/manyglass |     | - local runtimes (Ollama, llama.   |
   | (or app-data)  |     |   cpp, LM Studio) over loopback    |
   +----------------+     | - browser WebGPU workers           |
                          | - BYOK cloud providers             |
                          +------------------------------------+
```

### Why a Rust core with a local API and two front ends

- The engine stays in Rust: deterministic scheduling, compact storage, small binaries, easy tests. The CLI, browser UI, and desktop app share one core and one embedded UI.
- The **desktop shell** (`desktop/`, a standalone crate using tao + wry) shows the embedded UI in the OS webview (WebView2, WKWebView, WebKitGTK). It starts the API on an ephemeral localhost port and keeps data in the OS app-data folder. No browser tab, no Tauri CLI, no IPC rewrite.
- **Local models** run through loopback OpenAI-compatible runtimes (Ollama on 11434, llama.cpp server on 8080, LM Studio on 1234) with no API key. This avoids linking a C/C++ inference engine into the binary.
- The **browser UI** remains available. A browser tab can still be a compute worker for small WebGPU models (WebLLM); WebGPU is also present in WebView2 on Windows, but WebLLM in the desktop window is not tested yet.
- The same engine and UI can later be wrapped for mobile with Tauri 2, or served headlessly.

## 3. Core engine (`crates/manyglass-core`)

| Module | Responsibility |
|---|---|
| `scenario` | Scenario input, question, time horizon, run config, seeds |
| `graph` | Compact knowledge map: entities, groups, relations, evidence links |
| `agent` | Agent persona, stance, influence, activity, memory summary |
| `feed` | Posts, replies, likes, follows; small time-ordered log |
| `engine` | Round loop: choose active agents, build small prompts, apply actions, update stance |
| `inference` | `Model` trait and backends (browser worker, cloud BYOK, local endpoint, scripted test backend) |
| `providers` | BYOK provider presets, key store, cloud model (OpenAI-compatible, Anthropic, Google with structured output and retries) |
| `local` | Detect Ollama/llama.cpp/LM Studio on localhost and build a keyless model |
| `assets` | Embedded web UI files and the example scenario, shared by CLI and desktop |
| `store` | Run persistence in one SQLite file; export and delete |
| `aggregate` | Many-run aggregation: outcome distribution, timelines, swing groups |
| `report` | Readout builder: outcome probabilities, quotes, confidence notes |

### Round loop (deterministic given seed and model outputs)

1. Pick active agents for the round from activity and time-of-day weights (seeded RNG).
2. For each active agent, build a **small** prompt: persona line, current stance, the question, and a few feed items from followed agents or trending topics.
3. The model returns a compact structured action: `do nothing`, `post`, `reply`, `like`, or `repost`, plus a short text and a stance delta.
4. Apply the action to the feed and graph. Update influence from replies and likes.
5. Log the action with round, agent, reason summary, and tokens used.

Prompt budget is part of the design: each call targets a few hundred tokens in and a few dozen out. That is what makes many rounds on small models practical.

## 4. Storage

- One SQLite database per data directory (CLI default: `./data/manyglass.db`; desktop default: the OS app-data folder, for example `%LOCALAPPDATA%\Manyglass`).
- Tables: runs, rounds, agents, actions, snapshots. Blobs (seed text) are zstd-compressed.
- Runs are exportable as a single portable file and deletable from the CLI and the UI.
- Model weights are **never** stored by the engine. The browser or the local model server caches them.
- Size budget: the binary targets under 20 MB. A small scenario run should stay under a few MB.

## 5. Model backends

| Backend | Use |
|---|---|
| Local runtime (`--backend local`) | Auto-detected Ollama, llama.cpp server, or LM Studio on loopback; no API key. Small or large local models, any role. |
| Browser WebGPU worker | Crowd agents in the browser UI. Small models (0.5–1B), one loaded model shared by all agents. |
| BYOK cloud provider | Single-big-agent baseline, optional key agents, seed research, report; strong crowd model. |
| Local endpoint (`--backend openai`) | Any other OpenAI-compatible server with a key env var. |
| Scripted | Tests only. Never used in shipped flows. |

## 6. BYOK providers

- A built-in registry knows each provider's API style, base URL, and model-list endpoint.
- The user picks a provider and pastes an API key. The app fetches the model list and shows it. No URLs to type.
- Keys are stored locally in a private file (and never committed or logged).
- See [decisions/0004-byok-provider-registry.md](decisions/0004-byok-provider-registry.md).

## 7. Honest output

- One run is a story. Many runs (different seeds) give a distribution.
- The readout shows outcome counts, probabilities, and a confidence note that states the sample size and spread.
- The scoring page replays real, dated events and reports accuracy, cost, and time next to a single big-agent baseline and a base-rate baseline.

## 8. Non-goals for now

Accounts, payments, tokens, million-agent scale, training a model from scratch, cloud hosting. Mobile apps, installers/auto-update, and an in-app model download manager are later steps (see [decisions/0006-desktop-shell-and-local-models.md](decisions/0006-desktop-shell-and-local-models.md)).
