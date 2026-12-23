# Manyglass

> **A small lens on how crowds react.**

Manyglass is a local-first **scenario sandbox**. Give it a scenario or a document, and it grows a small simulated crowd of AI agents. The agents read, post, reply, like, and change their minds over many rounds. Run the same scenario many times and you get a range of likely outcomes, not one story.

Small on purpose: the engine is a single small Rust binary. The crowd runs on small models in your browser over WebGPU. Key agents, seed research, and the report can use a bigger local model or any cloud model you connect with your own key (BYOK). No Docker. No database server. No 100+ GB install.

**Status:** early development (pre-alpha). See [docs/ROADMAP.md](docs/ROADMAP.md).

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

## Planned architecture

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
4. Watch round-by-round progress, then read the rendered report. Saved runs are listed in the Saved runs tab.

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
```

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

Measured on Windows 11 (release build): binary **3.1 MB**; one 8-round, 12-agent run stored in a **72 KB** database file.

The browser WebGPU worker and BYOK panel are described in [Web UI and browser worker](#web-ui-and-browser-worker).

## Roadmap

See [docs/ROADMAP.md](docs/ROADMAP.md) for milestones. In short:

- **M0** — Repository, docs, workflow.
- **M1** — Core engine in Rust: scenario model, compact store, deterministic round loop, CLI with real model backends.
- **M2** — Browser crowd: WebGPU small models as workers, local web UI, live run view.
- **M3** — BYOK providers with presets and model selection; key agents and report.
- **M4** — Many runs, probabilities, counterfactual fork.
- **M5** — Scoring page on real past events; accuracy, cost, and time report.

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
