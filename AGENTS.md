# Agent guide

This file helps AI coding agents work on Manyglass. Humans are welcome to read it too.

## Project in one line

Manyglass is a small, local-first scenario sandbox: many small agents (0.5–1B models through a local runtime such as Ollama, LM Studio, or llama.cpp, or in the browser over WebGPU) simulate how a crowd reacts; a bigger local or BYOK cloud model handles key agents and the report. It runs as a CLI, a local browser UI, and a native desktop app.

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
- The desktop shell lives in `desktop/` (standalone crate, excluded from the main workspace). Build and test it with `--manifest-path desktop/Cargo.toml`. It must keep the same embedded UI and API as the CLI.
- Do not add telemetry or any network call that is not user-triggered or model-triggered.
- API keys stay local, are never logged, and must never appear in commits or issues.

## Current state

V1 base plan (M0–M4) is implemented: Rust engine with browser WebGPU worker and BYOK providers, multi-seed run reports with Wilson ranges and quotes, counterfactual fork, chat with any agent, and scoring on dated events (CLI, web UI, API). M5 adds a native desktop shell (`desktop/`, tao + wry), a keyless local model backend (Ollama, LM Studio, llama.cpp on loopback), a hardened Google Gemini backend (structured output, retries, header auth), and release-build/desktop CI workflows. See [docs/ROADMAP.md](docs/ROADMAP.md), live checks in [docs/research/v1-live-checks.md](docs/research/v1-live-checks.md) and [docs/research/v2-live-checks.md](docs/research/v2-live-checks.md), the desktop evaluation in [docs/research/desktop-pivot.md](docs/research/desktop-pivot.md), and design records in `docs/decisions/` (0006 covers the desktop/local decision).

Keep the repository private unless the owner asks to make it public.
