# Manyglass

> **A small lens on how crowds react.**

Manyglass is a local-first **scenario sandbox**. Give it a scenario or a document, and it grows a small simulated crowd of AI agents. The agents read, post, reply, like, and change their minds over many rounds. Run the same scenario many times and you get a range of likely outcomes, not one story.

Small on purpose: the engine is a single small Rust binary, and the same UI runs in a native desktop window (`manyglass-desktop`) or in a browser tab. The crowd runs on small models through a local runtime (Ollama, LM Studio, llama.cpp) or in the browser over WebGPU. Key agents, seed research, and the report can use a bigger local model or any cloud model you connect with your own key (BYOK). No Docker. No database server. No 100+ GB install.

**Status:** V1 (milestones M0–M4) is built and tested locally. V2 (milestone M5) adds a native desktop app, local model runtimes (Ollama, LM Studio, llama.cpp), and a hardened Gemini backend. See [docs/ROADMAP.md](docs/ROADMAP.md); real-model checks and open limits are in [docs/research/v1-live-checks.md](docs/research/v1-live-checks.md) and [docs/research/v2-live-checks.md](docs/research/v2-live-checks.md), and the desktop evaluation in [docs/research/desktop-pivot.md](docs/research/desktop-pivot.md).

---

## Why Manyglass

Tools like MiroFish and MiroShark proved the idea: a simulated crowd can help you think about how people may react. But they come with weight:

| Problem today | Manyglass answer |
|---|---|
| 100+ GB downloads (Docker images, graph servers, many model caches) | One small Rust binary, one compact local data file, and only the model you choose to download |
| Cloud-only crowd models: slow, costly, limited by rate limits | Small models (about 0.5–1B) run locally: in the desktop app through a local runtime, or in the browser on WebGPU |
| One run, one story | Every scenario can run many times (seeds) to show a range and probabilities |
| Hard to set up cloud providers | BYOK with provider presets: pick a provider, paste a key, pick a model |
| Forecasts with no check against reality | A scoring page that tests the crowd against real past events |

### Four commitments

1. **Small.** The binary, the data files, and the dependency tree stay lean. We measure size in CI.
2. **Local first.** Basic runs need no account, no API key, and no cloud.
3. **Honest about uncertainty.** We show ranges and confidence, not one confident story.
4. **Real models, real inputs.** No mock data and no canned demo answers.

## How it works

```
Seed  ->  Map  ->  Crowd  ->  Rounds  ->  Many runs  ->  Readout
```

1. **Seed.** You paste a scenario or upload a document (news, policy draft, product note, report) and ask a question.
2. **Map.** The engine extracts the key facts, people, groups, and relationships into a compact graph.
3. **Crowd.** Each person or group becomes an agent with a persona, a starting view, activity, and influence.
4. **Rounds.** Agents read a shared feed, post, reply, like, and update their views. Influence and stance move over time.
5. **Many runs.** The same scenario runs several times with different random seeds. Outcomes are counted, not guessed.
6. **Readout.** A report shows likely outcomes with probabilities, a timeline, the groups that swing the result, agent quotes, and a confidence note. You can also chat with any agent.

## What is included

- **Engine and store**: deterministic Rust round loop, one SQLite file, one binary. No Node, Python, Docker, or database server at runtime.
- **Desktop app**: `manyglass-desktop` opens a native window (WebView2 on Windows, WKWebView on macOS, WebKitGTK on Linux) on the same embedded UI and local API, keeps data in the OS app-data folder, and has a `--smoke` self-test. See [Desktop app](#desktop-app).
- **Real models**: local runtimes with no key (Ollama, LM Studio, llama.cpp, auto-detected on localhost), the browser WebGPU worker (WebLLM, small models), and BYOK cloud providers (OpenAI-compatible, Anthropic, Google). Keys are stored locally in `data/keys.json` or the desktop app-data folder.
- **Many runs**: `--runs N` runs seeds `S..S+N-1` and reports outcome shares with 95% Wilson ranges, mean-view spread, per-seed rows, quotes, and a confidence note. The web UI has the same view and a share table.
- **Counterfactual fork**: `manyglass fork <run-id> --at-round K --event "TEXT"` replays the stored run with the same seed and one injected event, saves the fork run, and prints a timeline and agent comparison.
- **Chat with an agent**: `manyglass chat <run-id> --agent NAME --message "..."` (or the **Ask an agent** box under a report) answers as one agent from its own record in that run.
- **Scoring on real events**: `manyglass score --events examples/events-2026.json --runs 5` scores graded crowd probabilities from the final mean view, a single big agent, and a base rate with Brier score, log loss, top-choice accuracy, calibration bins and ECE, Brier skill, calls, time, and optional cost. Use `--big-backend`, `--big-provider`, and `--big-model` to score a local small crowd against a separate big model. Add `--mode poll` to compare against one independent forecast per agent (one 0-100 number for two-option events, log-odds pooled, no feed; `--runs N` averages N independent polls per event). The Scoring tab shows the latest result and can run the bundled events with the browser worker. For a larger Track A benchmark, use `examples/events-30.json`: thirty resolved events (the clean 2026 set plus 22 sourced historical elections, referendums, sports finals and awards), with sources and limits in [docs/research/events-30.md](docs/research/events-30.md). For the Track B reaction benchmark, use `examples/events-track-b.json` with `--mode sim --forks`: 18 real product launch, pricing and PR crisis cases with known 90-day reversal outcomes, each with a knowledge map and one counterfactual fork; sources and limits are in [docs/research/events-track-b.md](docs/research/events-track-b.md). Sources and limits of the 2026-only set are in [docs/research/events-2026.md](docs/research/events-2026.md); `examples/events.json` is the older bundled demo set and is not a clean accuracy test.

Design notes and limits: [docs/research/methods.md](docs/research/methods.md), [docs/research/v1-live-checks.md](docs/research/v1-live-checks.md).

## Architecture

| Part | Choice | Why |
|---|---|---|
| Engine | **Rust** workspace (`manyglass-core` library + `manyglass` binary) | Tiny binary, fast, deterministic, one language for CLI and server |
| Crowd models | Small local models through **Ollama, LM Studio, or llama.cpp** (no key), or in the browser over **WebGPU** (WebLLM) | No API cost, private |
| Big models | Local (2–4B or larger) or **BYOK** cloud providers | Only for key agents, research, and the report |
| Storage | One compact local file (SQLite); runs can be exported and deleted | Small, inspectable, portable |
| Interface | CLI, local web UI served by the binary, and a native desktop shell (`desktop/`, tao + wry) | Same UI and API everywhere; desktop window needs no browser tab |
| Evaluation | Replay tests on real, dated events | We show accuracy, cost, and time |

Full details: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).
Design records: [docs/decisions/](docs/decisions/).

## BYOK providers

Bring your own key, like a coding agent. Pick a provider from a list. Paste only the API key. Manyglass already knows the endpoint and fetches the model list for you.

| Provider | Id | Status |
|---|---|---|
| OpenRouter | `openrouter` | CLI + web UI |
| OpenAI | `openai` | CLI + web UI |
| Anthropic | `anthropic` | CLI + web UI |
| Google Gemini | `google` | CLI + web UI |
| Groq | `groq` | CLI + web UI |
| DeepSeek | `deepseek` | CLI + web UI |
| Mistral | `mistral` | CLI + web UI |
| Together AI | `together` | CLI + web UI |
| xAI | `xai` | CLI + web UI |

In the web UI, open the **Providers (BYOK)** tab, pick a provider, paste the key, and select from the fetched model list. The CLI commands are:

```bash
manyglass providers                                   # list providers and key state
manyglass connect openrouter --api-key-env OPENROUTER_API_KEY
manyglass models openrouter --filter qwen            # pick a model
manyglass run examples/harbor-fees.json --backend provider \
  --provider openrouter --model qwen/qwen3-8b --seed 1
manyglass disconnect openrouter
```

Keys are stored on your device (in `data/keys.json`, readable only by you) and are never sent anywhere except that provider's API. Some providers list models without checking the key, so the first real run is the true key check.

## Web UI and browser worker

```bash
manyglass serve --port 8787
```

Open <http://127.0.0.1:8787>. The binary embeds the UI, so there is no Node build step.

1. **Browser worker**: pick a small model (about 0.4–1.5 GB, downloaded once and cached by the browser) and start the worker. It runs on WebGPU through WebLLM (`@mlc-ai/web-llm@0.2.89`). You need a current Chrome or Edge with hardware acceleration.
2. **Scenario**: edit the JSON or load the example. Set the seed and, if you want, a round override.
3. **Start run**: with the browser backend, the server sends each crowd prompt to the worker tab and waits for the JSON reply. With the provider backend, use a key from the Providers tab.
4. Watch round-by-round progress, then read the rendered report. With **Runs (seeds)** above 1 you get an outcome share table with 95% ranges. Under the report you can open the feed and agent cards and use **Ask an agent**. Saved runs are listed in the Saved runs tab.
5. Open the **Scoring** tab to see the latest score report. **Score sample events now** runs the bundled real events with the backend selected in the Run tab.

The server binds to `127.0.0.1` only. API calls that change state need the `X-Manyglass` header, so other web pages cannot start runs or touch keys.

## Desktop app

`manyglass-desktop` opens the same UI and API in a native window (WebView2 on Windows, WKWebView on macOS, WebKitGTK on Linux). No browser tab is needed. Data is stored in the OS app-data folder (`%LOCALAPPDATA%\Manyglass`, `~/Library/Application Support/Manyglass`, `~/.local/share/Manyglass`); `--data DIR` overrides it.

```bash
# Build and run (Linux needs libwebkit2gtk-4.1-dev, libgtk-3-dev, librsvg2-dev)
cargo run --manifest-path desktop/Cargo.toml --release

# Self-test: opens the window, checks the page, API, and WebGPU, prints one JSON line, exits 0 on pass
cargo run --manifest-path desktop/Cargo.toml --release -- --smoke
```

Release binaries for Windows, Linux, and macOS are built by the **Release builds** workflow: a `v*` tag publishes them as GitHub Release assets (Releases page), and a manual run with the optional `release_tag` input builds them and attaches them to a draft release for review. A manual run without a tag uploads workflow artifacts instead, which count against the Actions storage quota. The **Desktop** workflow checks Windows (build, tests, size budget) and Linux (WebKitGTK check) on each change. Measured on Windows 11: the desktop binary is **3.6 MB** and uses the system WebView2 runtime. WebGPU returned an adapter inside the desktop window on Windows, but WebLLM there is not yet tested; on macOS and Linux, use a local runtime for local models.

## Local models (no API key)

If Ollama, LM Studio, or llama.cpp server is running, Manyglass finds it automatically:

```bash
./target/release/manyglass run examples/harbor-fees.json --backend local --model qwen2.5:0.5b --rounds 2
./target/release/manyglass serve --port 8787   # UI: choose "Local model" as the backend
```

`GET /api/local` lists detected runtimes and models; loopback URLs only. Small models (0.5B) are fast but produce weak text; use a larger local model or BYOK cloud for chat, reports, and the big-agent baseline. See [docs/research/desktop-pivot.md](docs/research/desktop-pivot.md) for the evaluation and [docs/research/v2-live-checks.md](docs/research/v2-live-checks.md) for measured checks.

## Repository layout

```
crates/
  manyglass-core/   simulation engine, graph, storage, providers, local runtimes
  manyglass/        CLI and local server
desktop/            native desktop shell (tao + wry, separate crate)
web/                browser UI and WebGPU worker
docs/               architecture, roadmap, decisions, research
.github/            CI, desktop CI, release builds, issue and PR templates, Dependabot
```

## Quick start (developers, early engine build)

Requirements: Rust stable (with `rustfmt` and `clippy`).

```bash
cargo build --release

# Run the example scenario with the scripted test backend (not a real model)
./target/release/manyglass run examples/harbor-fees.json --backend scripted --seed 1

# Open the local web UI and browser WebGPU worker
./target/release/manyglass serve --port 8787

# Inspect local runs
./target/release/manyglass list
./target/release/manyglass show <run-id>
./target/release/manyglass stats

# Fork a stored run: same scenario and seed, one event injected at round 3
./target/release/manyglass fork <run-id> --at-round 3 \
  --event "The council cancels the parking fee." --source "City alert" \
  --backend openai --base-url http://127.0.0.1:8765/v1 --model local

# Chat with an agent from a stored run (leave out --message for a REPL)
./target/release/manyglass chat <run-id> --agent 1 \
  --message "What did you think of the fee?" \
  --backend openai --base-url http://127.0.0.1:8765/v1 --model local

# Score against the bundled real events (writes data/scores.json and data/scores.md)
./target/release/manyglass score --events examples/events.json --runs 3 \
  --backend openai --base-url http://127.0.0.1:8765/v1 --model local \
  --price-in 0.1 --price-out 0.4
```

`--backend provider --provider ID --model NAME` works the same way for `fork`, `chat`, and `score`. The scripted backend is a test double (fixed text, no real model); it is useful to check the flow without a model, not to produce results.

Use a real OpenAI-compatible model instead of the test backend:

```bash
export OPENAI_API_KEY=...
./target/release/manyglass run examples/harbor-fees.json \
  --backend openai --base-url https://openrouter.ai/api/v1 --model qwen/qwen3-8b --seed 1

# Run 5 seeds and print outcome shares (one seed is one sample)
./target/release/manyglass run examples/manyglass-review.json \
  --backend openai --base-url http://127.0.0.1:8765/v1 --model local \
  --seed 1 --runs 5 --report summary.md
```

Measured on Windows 11 (release build): CLI binary **3.4 MB**; desktop app **3.6 MB**; one 8-round, 12-agent run stored in a **72 KB** database file.

The browser WebGPU worker and BYOK panel are described in [Web UI and browser worker](#web-ui-and-browser-worker).

## Roadmap

See [docs/ROADMAP.md](docs/ROADMAP.md) for milestones. In short:

- **M0** — Repository, docs, workflow. Done.
- **M1** — Core engine in Rust: scenario model, compact store, deterministic round loop, CLI. Done.
- **M2** — Real models: browser WebGPU worker, BYOK providers, local web UI, live run view. Done.
- **M3** — Many runs: outcome distributions, Wilson ranges, quotes and confidence note, counterfactual fork, chat with any agent. Done.
- **M4** — Scoring page on real past events versus a single big agent and a base rate: Brier score, calibration, cost and time. Done.
- **M5** — Desktop and local models: native shell around the same UI and API, local runtimes (Ollama, LM Studio, llama.cpp), hardened Gemini backend, live checks, release-build workflow. Done.

Later, not committed: mobile apps (Tauri 2), installers and auto-update, in-app model manager, extra languages, domain packs.

## Contributing

Contributions are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) first. We use Conventional Commits, short-lived branches, and reviewed pull requests.

- [Code of Conduct](CODE_OF_CONDUCT.md)
- [Security Policy](SECURITY.md)
- [Changelog](CHANGELOG.md)
- [GitHub workflow](docs/GITHUB_WORKFLOW.md)

## Research

The background research on this space (MiroFish, MiroShark, OASIS, academic frameworks, forecasting benchmarks, finance agents) is in [docs/research/landscape.md](docs/research/landscape.md).

## License

[Apache-2.0](LICENSE). Manyglass is an independent project. It is not affiliated with MiroFish, MiroShark, OASIS, or any other project mentioned in the research notes.
