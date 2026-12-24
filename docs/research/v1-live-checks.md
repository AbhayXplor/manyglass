# V1 live checks (real browser, real model)

This page records what was actually run in a real browser with a real local model, what passed, what failed, and what is still open. Numbers here are observations from these checks, not benchmark claims.

## Environment

- Windows 11, release build of `manyglass` (about 3.5 MB).
- Browser: the preview Chromium on the local machine, WebGPU adapter `intel gen-12lp` (integrated GPU).
- Model: `SmolLM2-360M-Instruct-q4f16_1-MLC` through WebLLM 0.2.89, already cached by the browser. It is the weakest model in the picker. Prompt latency was about 7–10 s per short crowd prompt and up to about 20 s for a 160-token chat reply.
- The scripted backend was used only for CLI smoke checks (fixed text, no real model). It is not evidence of model quality.

## 1. Multi-seed run in the web UI (M3)

Scenario: 4 agents, 3 options (Angry backlash / Mixed reaction / Acceptance), 1 round, 2 seeds. Live result in the page:

- Progress showed Seed 1/2 then Seed 2/2; the run finished in about 70 s.
- Done response: `runs: 2`, `run_ids: [r-2384049f7ca0, r-aad68a4b297a]`.
- Shares: Angry backlash 0/2 (0%, range 0% to 66%), Mixed reaction 2/2 (100%, range 34% to 100%), Acceptance 0/2 (0%, range 0% to 66%).
- Mean view 45.2 +/- 1.4; 2 quotes.
- The UI showed the share table above the report; report sections included Outcome distribution, Mean view, Per seed, Voices from the runs, Confidence note, Feed (1), Agents (4).

Limit found: after the page is reloaded, opening one of the runs from Saved runs shows that seed's single-run report, not the multi-seed summary. The multi summary lives in the live done response. Storing the summary with a run group is a later improvement.

## 2. Chat with an agent in the web UI (M3)

Live run with 3 agents, 1 round, 1 seed: finished in about 32 s (3 prompts), outcome "Mixed reaction". The report showed the **Ask an agent** box with the 3 agents.

- **Bug found and fixed (issue #43):** the agent picker sent its 0-based option value, while the chat API reads numbers as 1-based. Every question failed with `invalid input: agent number 0 is outside 1..=3. Choose one of: Mara (1), Tom (2), Priya (3)`. The UI now sends `Number(value) + 1`.
- Re-check on a saved run with the fixed build: selected Mara, asked a question. The request was accepted, the worker answered 1 plain-text prompt, the reply appeared in the transcript, status cleared, and the Ask button re-enabled.
- Reply quality with SmolLM2-360M was poor. The reply started `I will ignore this. 100 percent is stronger than 2. ...` and repeated nonsense until the 600-character cap. The model echoed words from its action log ("ignore") and did not follow the "1 to 3 sentences" instruction. This is a weak-model limit, not a plumbing bug. Use a 1B+ model, Qwen2.5, or a cloud model for chat.

## 3. Scoring from the Scoring tab (M4)

Bundled sample events (`examples/events.json`: 4 dated events, 2 options each), browser worker on SmolLM2-360M, 1 seed per event, 1 round override, clicked **Score sample events now** in the Scoring tab.

- Finished in about 3.5 min: 28 worker prompts (24 crowd prompts, 4 big-agent prompts). Crowd calls 191.4 s, big-agent calls 15.7 s. `data/scores.json` and `data/scores.md` were written and the page rendered the report (7 sections, 4 tables, hint "Scoring finished and saved to data/scores.json.").
- Crowd Brier 0.500, big agent 0.533, base rate 0.306. Top-choice accuracy: crowd 75% (3/4), big agent 0% (0/4), base rate 50% (2/4). Crowd ECE 0.25, big agent ECE 0.0. Brier skill vs base: crowd -177.8%, big agent -2524%.
- Three of four big-agent replies could not be parsed as a probability list and fell back to uniform 50/50, flagged as "(parse fallback)" in the report. The one valid reply (World Cup final, [France 0.56, Argentina 0.44]) picked France, which was wrong.
- Crowd picks: Leave (right), Labour Party wins most seats (right), Argentina (right), Inter Milan (wrong for the 2023 final, which Manchester City won).
- With 1 seed the crowd is always 0% or 100% on every option, so these scores say nothing reliable about accuracy. They show the full path works and the metrics are computed from real worker output.

## 4. CLI smoke checks (scripted test backend, not real models)

Verified flows, output format, and error messages:

- `manyglass run examples/harbor-fees.json --backend scripted --rounds 3 --seed 2` then `manyglass fork <run-id> --at-round 2 --event "..." --source "City alert" --backend scripted`: rounds 0–1 showed diff +0.0, later rounds diverged; fork saved and compared.
- `manyglass chat <run-id> --agent 2 --message "..."` (one-shot) and an interactive two-turn session with `exit`; unknown agent error listed all 12 agents.
- `manyglass score --events examples/events.json --backend scripted --runs 2 --rounds 2 --price-in 1 --price-out 2`: report printed, `scores.json` + `scores.md` written, usage and cost filled, big-agent fallbacks flagged (the scripted backend outputs action JSON, not probabilities); `--runs 0` and missing `--events` gave clean errors.

## Still open or not verified

- **Cloud providers:** a real completion could not be checked in this cycle; the saved OpenRouter key returned HTTP 401 "API key expired". Provider request shapes are unit-tested; a live check with a fresh key is open.
- **Stronger browser models:** Llama-3.2-1B stalled on the integrated GPU in an earlier check. Qwen3-0.6B, Qwen2.5-0.5B, and 1B+ models in the browser worker were not re-checked with the V1 UI.
- **Real-model multi-seed scoring:** scoring with a real model ran only at 1 seed and 1 round. A meaningful score needs many events and several seeds, plus a stronger model for the big-agent baseline.
- **Chat and big-agent text quality:** weak 360M output is expected to be poor; no prompt tuning was done against a stronger local model in this cycle.
- **Multi-seed summary persistence:** the aggregate report is not stored as a group of runs yet (see check 1).
- **QLoRA fine-tuning** for better small-model text was not attempted (training project, out of runtime scope).
