# 0005 — M3–M4 design: many runs, fork, chat, scoring

- **Status:** accepted
- **Date:** 2026-12-24

## Context

V1 covers three questions beyond the core engine: how to read many runs honestly, how to compare a world with and without one event, how to let a user question an agent, and how to test the whole approach against real events. Each has a tempting shortcut that gives misleading results.

## Decision

- **Outcome shares from seeds** use a 95% Wilson interval, not a normal interval, because run counts are small and shares often sit at 0% or 100%.
- **Multi-run report** shows per-seed rows, share ranges, representative quotes, and a confidence note that says seeds are not independent real events.
- **Counterfactual fork** replays the stored scenario with the same seed and injects one synthetic event at round K. The event is a feed post with a source label, high feed visibility, no stance, and no social pull or reach credit. Comparison shows the round-by-round timeline, largest gap, agent shifts, and outcome change. The report says one pair is one sample.
- **Chat** is read-only and grounded only in the agent's own record from that run (persona, view, own posts and actions, injected events, chat history). The system prompt states it is a simulation, not a real person, and requires "I do not know" when the notes do not cover something. Numbers are 1-based agent positions.
- **Scoring** compares three forecasts on the same dated events: crowd outcome shares, one plain prompt to a single big agent (lenient JSON probability parsing, uniform fallback flagged), and a fixed pre-event base rate.
  - Multiclass Brier `sum((p - y)^2)`, log loss with a 0.001 floor, top-choice accuracy, Brier skill vs the base rate.
  - Calibration: 5 equal-width bins pooled over events and options, shown as a table with ECE beside it.
  - Cost and time: `CountingModel` per side (calls, characters, approximate tokens as chars/4, elapsed ms), optional USD prices per 1M tokens.
  - Results are saved to `data/scores.json` and `data/scores.md`; `GET /api/scores` serves them; `POST /api/scores` runs scoring with the shared model builder on the bundled `examples/events.json` (or a supplied set).

## Consequences

- Real scores need several seeds and many events before differences mean much; the reports state this.
- Small browser models (SmolLM2-360M) are weak at free-text chat and probability JSON; the parser falls back safely and flags it, and a bigger model is recommended for chat and the big-agent baseline.
- Stored runs from before this change still load: new `RunResult` and `Post` fields have serde defaults.
