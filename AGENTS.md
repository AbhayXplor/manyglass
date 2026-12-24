# Agent guide

This file helps AI coding agents work on Manyglass. Humans are welcome to read it too.

## Project in one line

Manyglass is a small, local-first scenario sandbox: many small agents (0.5–1B models in the browser over WebGPU) simulate how a crowd reacts; a bigger local or BYOK cloud model handles key agents and the report.

## Read first

1. [README.md](README.md)
2. [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)
3. [docs/ROADMAP.md](docs/ROADMAP.md)
4. [docs/GITHUB_WORKFLOW.md](docs/GITHUB_WORKFLOW.md)
5. [CONTRIBUTING.md](CONTRIBUTING.md)

## Rules of the road

- Work on a branch, open a pull request, let CI pass, squash-merge. Never push to `main` directly.
- Commit style: Conventional Commits, imperative mood, short subject. Small, focused commits.
- Keep the repo small: no model weights, no datasets, no build output, no secrets.
- Keep the install small: no Docker, no Python, no Node on the server, no database server.
- Use real models in shipped paths. The scripted backend is for tests only.
- Update `CHANGELOG.md` under `Unreleased` for user-visible changes.
- Add a record in `docs/decisions/` when you change an architectural choice.
- Rust: run `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, and `cargo test` before opening a PR.
- Do not add telemetry or any network call that is not user-triggered or model-triggered.
- API keys stay local, are never logged, and must never appear in commits or issues.

## Current state

V1 base plan (M0–M4) is implemented: Rust engine with browser WebGPU worker and BYOK providers, multi-seed run reports with Wilson ranges and quotes, counterfactual fork (CLI), chat with any agent (CLI/API/UI), and scoring on dated events (CLI plus Scoring tab and `POST /api/scores`). See [docs/ROADMAP.md](docs/ROADMAP.md), real-model checks and limits in [docs/research/v1-live-checks.md](docs/research/v1-live-checks.md), and design records in `docs/decisions/`.

Keep the repository private unless the owner asks to make it public.
