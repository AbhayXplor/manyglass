# Manyglass

> **A small lens on how crowds react.**

Manyglass is a local-first **scenario sandbox**. Give it a scenario or a document, and it grows a small simulated crowd of AI agents. The agents read, post, reply, like, and change their minds over many rounds. Run the same scenario many times and you get a range of likely outcomes, not one story.

Small on purpose: the engine is a single small Rust binary. The crowd runs on small models in your browser over WebGPU. Key agents, seed research, and the report can use a bigger local model or any cloud model you connect with your own key (BYOK). No Docker. No database server. No 100+ GB install.

**Status:** V1 base plan (milestones M0–M4) is built and tested locally. See [docs/ROADMAP.md](docs/ROADMAP.md); real-model checks and open limits are in [docs/research/v1-live-checks.md](docs/research/v1-live-checks.md).

---

## Why Manyglass

Tools like MiroFish and MiroShark proved the idea: a simulated crowd can help you think about how people may react. But they come with weight:

| Problem today | Manyglass answer |
|---|---|
| 100+ GB downloads (Docker images, graph servers, many model caches) | One small Rust binary, one compact local data file, and only the model you choose to download |
| Cloud-only crowd models: slow, costly, limited by rate limits | Small models (about 0.5–1B) run locally in the browser on WebGPU |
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

## What V1 includes

- **Engine and store**: deterministic Rust round loop, one SQLite file, one binary. No Node, Python, Docker, or database server at runtime.
- **Real models**: browser WebGPU worker (WebLLM, small models) and BYOK cloud providers (OpenAI-compatible, Anthropic, Google). Keys are stored locally in `data/keys.json`.
- **Many runs**: `--runs N` runs seeds `S..S+N-1` and reports outcome shares with 95% Wilson ranges, mean-view spread, per-seed rows, quotes, and a confidence note. The web UI has the same view and a share table.
- **Counterfactual fork**: `manyglass fork <run-id> --at-round K --event "TEXT"` replays the stored run with the same seed and one injected event, saves the fork run, and prints a timeline and agent comparison.
- **Chat with an agent**: `manyglass chat <run-id> --agent NAME --message "..."` (or the **Ask an agent** box under a report) answers as one agent from its own record in that run.
- **Scoring on real events**: `manyglass score --events examples/events.json --runs 5` scores crowd shares, a single big agent, and a base rate with Brier score, log loss, top-choice accuracy, calibration bins and ECE, Brier skill, calls, time, and optional cost. The Scoring tab shows the latest result and can run the bundled events with the browser worker.

Design notes and limits: [docs/research/methods.md](docs/research/methods.md), [docs/research/v1-live-checks.md](docs/research/v1-live-checks.md).

## Architecture

| Part | Choice | Why |
|---|---|---|
| Engine | **Rust** workspace (`manyglass-core` library + `manyglass` binary) | Tiny binary, fast, deterministic, one language for CLI and server |
| Crowd models | Small local models in the browser over **WebGPU** (WebLLM) | No install, no API cost, private |
| Big models | Local (2–4B) or **BYOK** cloud providers | Only for key agents, research, and the report |
| Storage | One compact local file (SQLite); runs can be exported and deleted | Small, inspectable, portable |
| Interface | CLI plus a local web UI served by the binary | Browser UI. Optional local helper later |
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

## Repository layout

```
crates/
  manyglass-core/   simulation engine, graph, storage, providers
  manyglass/        CLI and local server
web/                browser UI and WebGPU worker
docs/               architecture, roadmap, decisions, research
.github/            CI, issue and PR templates, Dependabot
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

Measured on Windows 11 (release build): binary **3.5 MB**; one 8-round, 12-agent run stored in a **72 KB** database file.

The browser WebGPU worker and BYOK panel are described in [Web UI and browser worker](#web-ui-and-browser-worker).

## Roadmap

See [docs/ROADMAP.md](docs/ROADMAP.md) for milestones. In short:

- **M0** — Repository, docs, workflow. Done.
- **M1** — Core engine in Rust: scenario model, compact store, deterministic round loop, CLI. Done.
- **M2** — Real models: browser WebGPU worker, BYOK providers, local web UI, live run view. Done.
- **M3** — Many runs: outcome distributions, Wilson ranges, quotes and confidence note, counterfactual fork, chat with any agent. Done.
- **M4** — Scoring page on real past events versus a single big agent and a base rate: Brier score, calibration, cost and time. Done.

Later, not committed: desktop shell, extra languages, domain packs.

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
