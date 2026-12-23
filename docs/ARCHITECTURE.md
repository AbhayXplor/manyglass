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

## 2. System overview

```
+--------------------------------------------------------------+
|  Browser (web UI)                                            |
|  - scenario form, run view, report, scoring page             |
|  - WebGPU worker: runs small models (0.5-1B) via WebLLM      |
+----------------------------+---------------------------------+
                             | HTTP + WebSocket (localhost)
+----------------------------v---------------------------------+
|  manyglass (Rust binary)                                     |
|  - CLI: run, serve, export, delete                           |
|  - local HTTP API and static UI host                         |
|  - manyglass-core: engine, scheduler, store, providers       |
+-----------+----------------------+---------------------------+
            |                      |
   +--------v-------+     +--------v-------------------+
   | SQLite file    |     | Model backends             |
   | data/manyglass |     | - browser WebGPU workers   |
   +----------------+     | - local model endpoint     |
                          | - BYOK cloud providers     |
                          +----------------------------+
```

### Why a Rust server plus a browser worker

- The browser is the best place to run small models on WebGPU without an install. A browser tab can also be a **compute worker**: the engine asks it to run a prompt, the tab answers with the model output.
- The engine stays in Rust: deterministic scheduling, compact storage, one binary, easy tests.
- The same engine can later compile to WebAssembly or ship inside a desktop shell without changing its core logic.

## 3. Core engine (`crates/manyglass-core`)

| Module | Responsibility |
|---|---|
| `scenario` | Scenario input, question, time horizon, run config, seeds |
| `graph` | Compact knowledge map: entities, groups, relations, evidence links |
| `agent` | Agent persona, stance, influence, activity, memory summary |
| `feed` | Posts, replies, likes, follows; small time-ordered log |
| `engine` | Round loop: choose active agents, build small prompts, apply actions, update stance |
| `inference` | `Model` trait and backends (browser worker, cloud BYOK, local endpoint, scripted test backend) |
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

- One SQLite database per data directory (default: `./data/manyglass.db`).
- Tables: runs, rounds, agents, actions, snapshots. Blobs (seed text) are zstd-compressed.
- Runs are exportable as a single portable file and deletable from the CLI and the UI.
- Model weights are **never** stored by the engine. The browser or the local model server caches them.
- Size budget: the binary targets under 20 MB. A small scenario run should stay under a few MB.

## 5. Model backends

| Backend | Use |
|---|---|
| Browser WebGPU worker | Crowd agents. Small models (0.5–1B), one loaded model shared by all agents. |
| BYOK cloud provider | Single-big-agent baseline, optional key agents, seed research, report. |
| Local endpoint (OpenAI-compatible) | Optional larger local models for key agents and report. |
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

## 8. Non-goals for v1

Accounts, payments, tokens, million-agent scale, training a model from scratch, mobile apps, cloud hosting.
