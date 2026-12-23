# 0002 — Rust core and one compact local file

- **Status:** accepted
- **Date:** 2026-12-23

## Context

MiroFish needs Python, Node, Docker, Zep Cloud, and local model caches. One test run used more than 130 GB of disk. Users want a small install that does not crash their devices.

## Decision

- The engine is a **Rust workspace**: `crates/manyglass-core` (library) and `crates/manyglass` (binary with CLI and local server).
- No Docker, no Python, no Node on the server, no external database server.
- All run data lives in **one SQLite file** in a data directory (`data/manyglass.db` by default).
  - Compressed seed text and compact rows.
  - Runs can be exported as one file and deleted.
- Model weights are never bundled or stored by the engine. The browser or a local model server owns its cache.
- Size budgets: binary target under 20 MB; a small scenario run under a few MB. CI checks the release binary size.

## Alternatives considered

- **Python + FastAPI:** fast to write, but needs a runtime and virtualenv; packaging is heavy.
- **Go:** small binaries, but weaker for later WebAssembly reuse of the core.
- **JSON files on disk:** simple, but slow and fragile for many runs and concurrent access.

## Consequences

- Rust build toolchain is required for development.
- The core library stays free of OS-specific code so it can later compile to WebAssembly or run inside a desktop shell.
