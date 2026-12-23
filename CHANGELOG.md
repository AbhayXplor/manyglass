# Changelog

All notable changes to Manyglass are recorded here.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
The project follows [Semantic Versioning](https://semver.org/) once it reaches 0.1.0.

## [Unreleased]

### Added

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
