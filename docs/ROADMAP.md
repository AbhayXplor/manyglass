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
- [ ] Report with quotes, probabilities, and confidence note
- [x] Outcome distribution and multi-run reports in the web UI
- [ ] Counterfactual fork: inject an event, compare timelines
- [ ] Chat with any agent

## M4 — Scoring page
- [ ] Import dated events with known outcomes
- [ ] Score crowd runs vs single big agent vs base rate
- [ ] Brier score, calibration, cost per run, time per run
- [ ] Public results page in the UI

## Later (not committed)
- Desktop shell (Tauri) and tiny Rust helper for weak GPUs
- Extra languages
- Domain packs (PR, policy, product launches)
