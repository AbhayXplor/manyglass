# Changelog

All notable changes to Manyglass are recorded here.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
The project follows [Semantic Versioning](https://semver.org/) once it reaches 0.1.0.

## [Unreleased]

### Added

- Track B reaction benchmark set `examples/events-track-b.json`: 18 real product launch, pricing and PR crisis cases (9 reversals, 9 kept) from 2011-2025 with 90-day outcomes, source URLs, pre-outcome scenarios, six personas, compact real-entity knowledge maps, and one counterfactual fork per case. Sources, outcome rules and leakage limits are in `docs/research/events-track-b.md`; a validation test checks balance, sources, maps and forks.
- Counterfactual fork scoring: `manyglass score --events ... --mode sim --forks` also runs each event with its fork injected at the same seed, compares baseline and fork mean views, reports direction hits, mean shift in the expected direction and per-event results, and saves the fork summary in `scores.json` (`ScoreFile.forks`). `ForkDirection`, `ForkCase`, `ForkBenchSummary`, `score_event_forks` and `render_fork_score_markdown` are exported from core.
- Scoring crowd mode `poll`: `manyglass score --mode poll` asks every agent once for an independent probability forecast (JSON schema, optional persona line, no feed) and pools the valid answers with a clipped log-odds mean. Two-option events ask for one 0-100 number for the first option; events with three or more options ask for a probability list. `--runs N` repeats the poll N times per event and averages the probabilities, and parse fallbacks are summed across runs and counted per event and in the summary. The default stays `sim` (multi-round feed simulation); poll is a lower-call comparison baseline and a route for hybrid priors.
- Scoring now uses graded crowd probabilities: each run's final mean view maps linearly onto the ordered option anchors (0 = first option, 100 = last option), averaged over seeds. Previously the crowd probability was the share of runs that landed in each outcome bucket, which was always 0% or 100% with one seed and could not be scored for calibration. Multi-option mapping and ECE bin-edge rounding are unit-tested.
- `manyglass score` accepts separate big-agent backend flags: `--big-backend`, `--big-provider`, `--big-model`, `--big-base-url`, and `--big-api-key-env`. Omitted big flags inherit the crowd backend, so `--big-model` alone switches only the big model while `--big-backend provider --big-provider google ...` can pair a local small crowd with a cloud big agent.
- Track A benchmark set `examples/events-30.json`: 30 binary resolved events (the 8 clean 2026 events plus 22 historical elections, referendums, sports finals and the 2024 Best Picture Oscar), with sourced pre-event base rates, balanced starting views and mixed option sides. Sources and limits are in `docs/research/events-30.md`; a validation test checks all 30 events.
- Clean 2026 benchmark set `examples/events-2026.json` with eight binary events, balanced starting views, mixed outcome sides, and rough pre-event base rates. Sources and limits are in `docs/research/events-2026.md`; a validation test enforces the balance and option-side properties.

### Docs

- Track B results on the 18-case reaction set (`docs/research/track-b-18.md`): feed simulation and counterfactual fork comparison for llama3.2:1b, qwen2.5:1.5b and qwen2.5:3b; llama best baseline (0.476 Brier, 66.7% accuracy), qwen1.5 0.522, qwen3b flat cold-start 0.500; fork direction hits 44-61%; Gemini Flash-Lite 18/18 shows memorisation leakage.
- Track A results on the 30-event set (`docs/research/track-a-30.md`): three-run poll comparison for llama3.2:1b, qwen2.5:1.5b and qwen2.5:3b vs Gemini Flash-Lite and base rate; best small model qwen2.5:3b at 0.490 Brier vs base 0.402 and big 0.364; category split and limits.
- M6 small-model research notes (`docs/research/m6-small-models.md`): clean 2026 benchmark for six Ollama models, feed simulation vs single big agent vs base rate, prompt-sensitivity findings, three-model ensemble, independent agent poll mode, and next experiments (scalar forecast, hybrid prior, grounded stance updates).
- Desktop pivot evaluation (`docs/research/desktop-pivot.md`), decision record 0006 (desktop shell + local runtimes), and V2 live checks (`docs/research/v2-live-checks.md`: Gemini 3.5 Flash-Lite run/fork/chat/score, Gemini 3.8 Flash attempt, Ollama qwen2.5:0.5b run, desktop `--smoke`, rate limits, open items).
- README, ARCHITECTURE, AGENTS, and ROADMAP updated for the desktop app, local models, and milestone M5.
- V2 live checks also record the release-workflow verification: draft GitHub Release with Windows, Linux, and macOS binaries, and the downloaded Windows desktop `--smoke` pass.

### Changed

- Release builds workflow: a `v*` tag now publishes the CLI and desktop binaries as GitHub Release assets, and a manual run with the optional `release_tag` input attaches them to a draft release for review. Manual runs without a tag still upload workflow artifacts. Release assets do not use the Actions artifact storage quota, which failed the first release run, and they are downloadable from the Releases page.

### Fixed

- Web UI: the local runtime picker now says "1 model" instead of "1 models" when a runtime has one model.
- Google thinking models: output requests get 512 extra tokens of headroom, and non-lite `gemini-3*` models request `thinkingConfig.thinkingLevel = LOW`, so a small reply budget is not used up by internal thinking. Verified with one `gemini-3.5-flash` chat call (complete reply in 45 s); `gemini-3.8-flash` returned HTTP 503 during the check and is not yet verified live.
- Google Gemini backend: send the key in the `x-goog-api-key` header (no key in the URL), skip thought parts, join text parts, report blocked prompts and empty replies clearly, retry HTTP 429/5xx with the Retry-After or RetryInfo wait, and send the crowd action JSON schema as structured output when the model accepts it.

### Added

- Desktop app shell (`desktop/` crate, `manyglass-desktop` binary): a native window around the embedded UI and local server on an ephemeral 127.0.0.1 port. WebView2 on Windows, WKWebView on macOS, WebKitGTK on Linux. Data lives in the OS app-data folder unless `--data` is given; `--smoke` checks the page, API, and WebGPU in the webview and prints a JSON line. Added Desktop CI (Windows build/tests/size, Linux WebKitGTK check) and a release-build workflow for Windows, Linux, and macOS.
- Core `assets` module holds the embedded web UI files and example scenario for both the CLI server and the desktop shell; `spawn_local_server` starts the API on an ephemeral localhost port.
- Repository foundation: README, architecture, roadmap, design records, contribution, security, and conduct documents.
- Research notes on the prediction and simulation landscape in `docs/research/landscape.md`.
- GitHub workflow: issue templates, pull request template, CI, Dependabot.
- Rust workspace: `manyglass-core` engine library and `manyglass` CLI.
- Scenario model with knowledge map, agents, groups, and ordered outcome options.
- Seeded, deterministic round loop: feed selection, small prompts, JSON action parsing, stance and influence updates, per-round snapshots.
- Model trait with two backends: an OpenAI-compatible HTTP backend and a scripted test backend (tests only).
- Compact SQLite store: save, list, load, export, delete with vacuum, size stats. One file per data directory.
- Markdown readout with outcome, timeline, groups, quotes, and caveats.
- CLI commands: `run`, `list`, `show`, `export`, `delete`, `stats`.
- Example scenario in `examples/harbor-fees.json`.
- CI: rustfmt, clippy, tests, release build, and a 20 MB binary size budget.
- BYOK provider registry: OpenRouter, OpenAI, Anthropic, Google Gemini, Groq, DeepSeek, Mistral, Together AI, and xAI presets with built-in endpoints and env vars.
- Model listing for OpenAI-compatible, Anthropic, and Google APIs.
- `CloudModel` backend for all three API styles.
- Local key store (`data/keys.json`, user-only permissions): save, load, mask, remove.
- CLI: `providers`, `connect`, `models`, `disconnect`, and `run --backend provider`.
- Engine progress events (`simulate_with_progress`) and `Store::save_run_as` for server-driven runs.
- `BrowserPool` model backend: queue inference jobs for browser WebGPU workers with clean timeouts.
- Local HTTP API (`server` module): start browser/provider runs, live round progress, stored run reports, delete, browser worker queue, and BYOK key/model endpoints. Binds to localhost only and guards mutations with the `X-Manyglass` header.
- Web UI embedded in the binary (`web/`): browser WebGPU worker (WebLLM 0.2.89, small models 360M-1.7B), scenario editor with example, browser/provider backends, live round progress, rendered reports, BYOK providers panel, saved runs list.
- CLI: `serve [--port 8787] [--data DIR]` opens the local web UI.
- Dependabot: removed the `npm` entry because `web/` has no Node build step.
- Crowd dynamics: lenient action parsing (recovers cut-off JSON), prompt field order that puts key fields first, bounded-confidence social pull on like/reply/repost, target-less engagement falls back to the newest feed item, feed ranking by follows/likes/similarity/recency with one outside-follow slot, and round-by-round reach decay.
- Multi-seed runs (M3 start): `summarize()` aggregates outcome shares, mean view mean/sd/min/max, and per-seed rows; `render_multi_markdown()` renders a summary report; CLI `run --runs N` runs seeds `S..S+N-1`, saves each run, and prints the outcome distribution.
- Research notes: `docs/research/methods.md` (crowd-dynamics review) and `docs/research/m2-real-run.md` (real Qwen2.5-0.5B baseline vs improved results on `examples/manyglass-review.json`).
- `examples/manyglass-review.json` (Manyglass project review scenario) and `scripts/analyze_run.py` (run quality readout).
- Empty-feed handling: the prompt tells agents to post or ignore when the feed is empty; a target action with real text on an empty feed becomes a post; template placeholders (`max 15 words`, etc.) are never used as content.
- Web UI: SmolLM2-360M marked as weak JSON with a tip to pick 1B or larger; browser WebGPU live check results added to the research notes.
- Browser worker: JSON-schema constrained decoding (WebLLM `response_format` with the action schema), so replies are always valid JSON with the right field types; falls back to a plain prompt if a model cannot compile the grammar.
- Action schema is per prompt: on an empty feed only `ignore`/`post` with a null target are allowed; otherwise the target must be null or one of the feed ids on screen, so models cannot invent targets.
- Prompt: removed the JSON template placeholders (`max 15 words`, `max 12 words`, and descriptive placeholders) that small models echoed; the keys are now listed in words only.
- Template echo filter also covers `a short reason`, `a short message`, and similar placeholder phrases.

### Added

- Web UI run view: feed posts (newest items with author, kind, likes, text) and agent cards (group, start/end view, change, influence) shown under the report for live and saved runs; all text is HTML-escaped.

### Added

- Web UI multi-run: a Runs (seeds) field (1 to 20) sends `runs` to `POST /api/runs`; the server runs seeds in order, saves each run, reports combined progress, and returns the multi-run summary and report; the UI shows an outcome share table with 95% ranges and the multi-run report.

### Added

- Counterfactual fork: `Intervention` injects one external event as a synthetic feed post at round K (source label, high visibility, no stance, no social pull). `simulate_with_interventions` replays the same scenario and seed; `compare_fork` and `render_fork_markdown` show round-by-round gaps, the largest gap, agents that moved most, and outcome changes; CLI `manyglass fork <run-id> --at-round K --event TEXT [--source NAME] [--report FILE]` saves the fork run. Single-run reports list injected events.

### Added

- Chat with any agent: `chat` module (`resolve_agent`, `build_chat_prompt`, `chat_with_agent`, `ChatMessage`) answers as one agent from the stored run (persona, view, own posts and actions, injected events; says it is a simulation, not a real person; must say when it does not know; plain-text reply, think blocks stripped, 600-char cap). CLI `manyglass chat <run-id> [--agent NAME|INDEX] [--message TEXT]` (one-shot or REPL). Server `POST /api/runs/{id}/chat` `{agent, message, history?, backend?, provider?, model?}`. Web UI: 'Ask an agent' box under live and saved reports.

### Added

- Scoring against real events: `score` module (`EventSet`, `EventCase`, `score_events`, `render_score_markdown`, `CountingModel`, `ScoreFile`). Crowd outcome shares over seeds, a single big-agent forecast per event (lenient JSON probability parsing, uniform fallback flagged), and a base-rate baseline. Metrics: multiclass Brier score, log loss with a 0.001 floor, top-choice accuracy, pooled reliability bins with ECE, Brier skill vs base rate, calls, approximate tokens, elapsed time, and optional USD cost (`--price-in`, `--price-out`). CLI `manyglass score --events FILE --backend ... --runs N [--rounds N]` writes `data/scores.json` and `data/scores.md`; `GET /api/scores`; web UI Scoring tab. `examples/events.json` with four dated events (Brexit 2016, UK election 2024, World Cup 2022 final, Champions League 2023 final).
- Web UI scoring: the Scoring tab has Seeds per event, Rounds (optional), and a 'Score sample events now' button that runs scoring with the backend selected in the Run tab on the bundled sample events; `POST /api/scores` runs scoring with the shared model builder (events optional, default bundled; runs default 1), saves `data/scores.json` and `data/scores.md`, and returns the report. Core `example_event_set()` / `EXAMPLE_EVENTS_JSON` bundle the sample events in the binary.

### Changed

- Multi-run summary: each outcome share now has a 95% Wilson interval (`low`, `high`); `MultiRunSummary` includes up to 5 representative quotes (`RunQuote`) from the runs; the multi-run report shows the range column, a quotes section, and a confidence note; CLI `--runs` prints the ranges.
- Self-consistency wrapper `SelfConsistent<M>`: samples a request N times, keeps the majority action (first sample on a tie) with the median delta, and takes text/target/reason from the median sample. CLI flag `run --samples N` (1 to 10, default 1); cost scales with N.
- Model-chosen view changes are damped by `MODEL_DELTA_SCALE` (0.5): one action moves an agent by at most +/-7.5 from the model delta, before the social pull.

### Fixed

- Web UI chat box sent a 0-based agent index while the chat API reads numbers as 1-based, so every question failed with "agent number 0 is outside 1..=3". It now sends the 1-based number (found in the live browser check with SmolLM2).

### Docs

- Research notes updated with the JSON-schema browser live check (SmolLM2-360M before/after, Llama-1B stall on the integrated GPU), a DYOR note on the Gemini suggestion, and the damped-delta / self-consistency tuning additions.
- V1 close-out: README and AGENTS current state updated; M3–M4 design review added to `docs/research/methods.md`; `docs/decisions/0005-m3-m4-scoring-fork-chat.md`; real browser checks recorded in `docs/research/v1-live-checks.md`.

<!--
Add entries under Unreleased as you work:

### Added
- New feature.

### Changed
- Change in existing behavior.

### Fixed
- Bug fix.

### Docs
- Documentation change.
-->
