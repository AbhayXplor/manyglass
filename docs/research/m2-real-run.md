# M2 real-model run: baseline vs improved engine

Date: 2026-12-23. Machine: Windows 11 laptop, RTX 4060 Laptop (web test not used here). Runtime: `llama.cpp` build `b13665` CPU x64, `llama-server` on `127.0.0.1:8765`. Model: **Qwen2.5-0.5B-Instruct Q4_K_M** (491 MB GGUF, 0.5B parameters). Mean time: about **1.9 s per crowd call** with a short prompt.

Scenario: [`examples/manyglass-review.json`](../../examples/manyglass-review.json). It feeds the Manyglass project itself into the crowd: an open-source Rust crowd-sandbox with a browser WebGPU worker, BYOK providers, and a planned scoring page. 12 personas in 5 groups (developers, skeptics, researchers, early users), 8 rounds, starting mean view **51.0/100** (bucket "Maybe"). Outcome buckets: 0–33 "No", 33–67 "Maybe", 67–100 "Yes".

Both runs used the same command shape:

```bash
MG_LOCAL_KEY=local manyglass run examples/manyglass-review.json \
  --backend openai --base-url http://127.0.0.1:8765/v1 --model qwen2.5-0.5b \
  --api-key-env MG_LOCAL_KEY --seed 1 --data <dir> --report out.md
```

Readouts with `python scripts/analyze_run.py <exported-run.json>`.

## Baseline engine (before PR #16)

Seed 1 only:

| Measure | Value |
|---|---|
| Turns | 79 |
| Ignored turns | **65 (82.3%)** |
| Why ignored | 56 `missing target`, 5 `bad json`, 1 `no json`, 1 `max 12 words`, 1 `max 2 words` |
| Engaged actions | 8 posts, 6 likes, 0 replies, 0 reposts |
| Engaged turns with a nonzero delta | 7 of 14; sum +85.0, max +15.0 |
| Agents that never moved | **6 of 12** |
| Mean view timeline | 51.0 → 51.8 → 51.8 → 51.8 → 53.1 → 55.2 → 56.8 → 58.1 → 58.1 |
| Outcome | Maybe (58.1) |

What went wrong:

1. **The engine dropped most turns.** The 0.5B model often said `like` or `reply` with `"target": null`, or ran out of tokens in the middle of `text` (field came before `action`/`delta`). The engine treated all of these as `ignore`, so the crowd barely moved.
2. **No social influence.** A like did not move the liker toward the author at all. Stance moved only by the model's own `delta`.
3. **Dead agents.** Half the personas never changed view in 8 rounds.
4. **Text quality was low.** Posts repeated the prompt words ("Manyglass's Brier scores and real events will be reviewed for public use"). This is a model limit, not an engine bug.

## Improved engine (after PR #16, before M3 UI work)

Changes: prompt field order (key fields first), recovery of cut-off JSON, target-less like/reply/repost reacts to the newest feed item, bounded-confidence social pull (0.25 × action weight × author influence × exp(-diff²/1800)), feed ranking with an outside-follow slot, reach decay 0.8 per round.

| Measure | Seed 1 | Seed 2 | Seed 3 |
|---|---|---|---|
| Turns | 79 | 80 | 81 |
| Ignored turns | 18 (22.8%) | 19 (23.8%) | 12 (14.8%) |
| Main ignore reasons | 9 `max 12 words`, 6 `missing target` | model chose `ignore`, 3 `max 12 words` | 7 `missing target`, 3 `max 12 words` |
| Engaged actions | 16 post, 32 like, 10 repost, 3 reply | 11 post, 34 like, 15 repost, 1 reply | 12 post, 36 like, 20 repost, 1 reply |
| Deltas on engaged turns | 51 of 61 nonzero; sum -28.2; range -17.8..+15.2 | 57 of 61 nonzero; sum +84.3; range -18.7..+15.0 | 61 of 69 nonzero; sum +182.0; range -16.6..+18.1 |
| Mean view timeline | 51.0 → 54.0 → 48.6 | 51.0 → 52.6 → 57.7 | 51.0 → 48.7 → 66.2 |
| Agents that never moved | 0 of 12 | 0 of 12 | 0 of 12 |
| Final mean view | 48.6 | 57.7 | 66.2 (just under the "Yes" line at 66.7) |
| Outcome | Maybe | Maybe | Maybe |

Agent movement is now two-sided. Examples:

- Seed 1: Maya (developer, 62) fell to 29.6 (-32.4), Raj (developer, 55) rose to 94.0 (+39.0), Sam (researcher, 45) fell to 19.9.
- Seed 2: Leo (developer, 70) rose to 88.3, Tom (skeptic, 35) fell to 24.6.
- Seed 3: Ana (skeptic, 40) rose to 88.3 (+48.3), Tom rose to 79.8 (+44.8), Maya fell to 50.4.

## Is it accurate, or is it random?

What the evidence supports:

- **Not dead, not uniform.** Engagement rose from 14 to 58–69 turns per run. Every agent now moves. Deltas have both signs. Actions are spread over post, like, repost, and (a few) reply.
- **Seed matters.** The same scenario and model gave final means 48.6, 57.7, and 66.2 across three seeds. That is a 17.6-point spread. One run is clearly one sample; a single-run bucket is fragile (seed 3 landed 0.5 points below the next outcome bucket).
- **Outcome stayed "Maybe" in all three seeds.** The crowd did not flip to "No" or "Yes". That is a reasonable, stable read for an early project, but three runs cannot prove calibration.

What the evidence does **not** support yet:

- **No accuracy claim.** There is no ground truth here; the question is about the future. Accuracy needs real dated events with known outcomes (M4) and baselines: a single big model asked the same question, and the base rate.
- **0.5B text is poor.** Posts are short and repetitive ("Manyglass receives community feedback for public use"). The crowd's *direction* is usable; its *quotes* are not worth reading yet. A 1B–3B model (browser WebGPU or local GGUF) should improve text and JSON adherence.
- **Herding is possible.** Seed 3 rose +15.2 points in 8 rounds; agents moved up to +48 points. The model's `delta` range (-15..+15) is wide for one like or post. A damped model delta and self-consistency (for example 2–3 samples, majority action, median delta) are the next tuning candidates.
- **Browser WebGPU worker not exercised live in this test.** The server + worker queue path was tested with a simulated worker in `cargo test`; the CLI path above uses a real model. The WebGPU browser run needs a real browser check.

## Browser WebGPU live check

After the CLI runs, the browser worker was exercised live: `manyglass serve`, opened in the preview Chromium browser. WebGPU reported `intel gen-12lp` (the browser used the integrated GPU).

- **Load:** SmolLM2-360M-Instruct-q4f16_1-MLC downloaded (~127 MB of weights reported in progress) and loaded as a browser worker in about 25 seconds; first load only.
- **Run:** the example scenario (`examples/harbor-fees.json`, 12 agents) with 2 rounds, browser backend. 20 prompts were answered by the worker in about 60 seconds (~3 s per prompt on the integrated GPU). The run finished, saved to SQLite, and the rendered report appeared in the UI.
- **Pipeline result:** the server → long-poll worker queue → WebGPU generation → engine → store → report path works end to end.
- **Model result:** SmolLM2-360M was not usable for this task. Every one of the 20 turns ended as `ignore`: 10 `missing target` (it chose like/reply/repost with no target on an empty feed), 6 with `max 12 words` as the reason, 3 `no json`, 1 `bad json`. Its `text` and `why` fields were template echoes (`"max 15 words"`, `"max 12 words"`). The timeline stayed flat at 48.8, the starting mean.

What this changed:

1. The web UI now marks SmolLM2-360M as "weak JSON" and tells users to pick Llama 3.2 1B or larger if most turns show as ignore. The default stays Llama 3.2 1B.
2. Prompt: an empty feed now says there is nothing to like, reply to, or repost, and asks for `post` or `ignore`.
3. Engine: a like/reply/repost with no target on an empty feed becomes a post when there is real text. Template placeholders (`max 15 words`, `max 12 words`, `max 22 words`) are never used as post text or reasons.

Lesson: 360M models echo the JSON template. A live browser run on the default 1B model (or Qwen2.5-0.5B, which worked over the CLI path) is the next check.

## Browser worker with JSON-schema constrained decoding (PR #24)

Gemini suggested that a JSON example in the prompt makes small models echo placeholders, and that WebLLM's grammar-constrained generation (`response_format` with a JSON schema) should replace it. **Checked against the WebLLM 0.2.89 docs and examples**: WebLLM does support `response_format: { type: "json_object", schema: <schema string> }` (and an EBNF `grammar` type), implemented with xgrammar. It guarantees valid JSON that fits the schema. It does **not** make a weak model choose good actions, and it does not stop it copying prompt words.

What changed:

- The action schema is built per prompt. On an empty feed only `ignore` and `post` are allowed and `target` must be null. On a non-empty feed, `target` is null or one of the feed ids on screen, so a model cannot invent a target id.
- The browser worker passes the schema to WebLLM. If a model cannot compile the grammar, it retries without it and the worker shows `JSON schema: off`.
- The prompt lists the keys in words only. The JSON template placeholders are gone, so there is nothing like `max 15 words` to echo.
- The echo filter also drops `a short reason`, `a short message`, and similar phrases.

Live checks in preview Chromium (WebGPU Intel gen-12lp), `examples/harbor-fees.json`, 1 round, browser backend:

| Model and schema | Turns | Valid JSON | Engaged | Ignored | Posts / likes | Notes |
|---|---:|---:|---:|---:|---|---|
| SmolLM2-360M, no grammar (PR #22, 2 rounds) | 20 | 11 | 0 | 20 | 0 / 0 | 9 `no json`/`bad json`, 6 template echoes |
| SmolLM2-360M, static schema | 11 | 11 | 9 | 2 | 7 / 2 | 1 invented target (`46665307`); echoed `a short reason` / `a short message` |
| SmolLM2-360M, per-prompt schema | 11 | 11 | 5 | 6 (all model `ignore`) | 3 / 2 | Targets were 1, 2 or null only; text still incoherent |

One agent of the 12 was skipped each round by the activity roll, so 11 turns is expected for one round.

The grammar fixed the structure: no `no json`, no `bad json`, no missing or invented targets, no template echoes. The 360M model still writes poor text and often picks `ignore`. That is a model-size limit, not a parsing limit.

Llama-3.2-1B (the default browser model) loaded and became ready in the same browser, but the 1-round run with the same schema stayed at round 0 with one job pending for more than 10 minutes while the page main thread was busy. The browser tab and server were stopped. The cause is not proven: it could be 1B inference speed on the integrated GPU, or grammar compile time for its tokenizer. Retest on a machine with a stronger GPU.

On the rest of the suggestion: a QLoRA fine-tune of SmolLM2-360M or Qwen2.5-0.5B on a local GPU is a reasonable later path for text quality, but it adds training code and Python tooling, so it is out of scope for this runtime step.

## Engine tuning after the real runs (PR #26, PR #28)

- **Damped model deltas** (`MODEL_DELTA_SCALE = 0.5`): one action's model delta is at most +/-7.5 before the social pull. Earlier 0.5B runs used the full +/-15 range, and agents moved up to 48 points in 8 rounds.
- **Self-consistency** (`SelfConsistent<M>`, CLI `run --samples N`, 1 to 10): sample a turn N times, keep the majority action (first sample wins a tie) and the median delta among samples with that action, and take text, target, and reason from the median sample. Cost scales with N.
- Both changes have unit tests. Neither has a real-model before/after table yet: the browser 1B check did not finish, and the 0.5B llama.cpp server from the first runs was removed. The next real-model run should repeat seeds 1–5 with `--samples 1` and `--samples 3`.

## Next steps (in order)

1. **Re-run the 0.5B CLI comparison** (seeds 1–5) with damped deltas and `--samples 1` vs `--samples 3` to measure seed spread and herding before/after.
2. **Browser check on a stronger GPU**: Llama-3.2-1B and Qwen2.5-0.5B in the browser worker with the schema; find out why 1B stalled on the integrated GPU.
3. **Web UI for many runs**: a `--runs`-style option in the UI and multi-run shares on screen (uses `summarize()` which is already in core).
4. **Web UI run view**: feed posts and agent cards.
5. **Compare models**: Qwen2.5-0.5B vs Llama-3.2-1B (browser default) vs Qwen2.5-1.5B or Qwen3-1.7B on the same 5 seeds. Skip SmolLM2-360M for structured JSON tasks unless it is fine-tuned.
6. **M4 scoring page**: 15–30 dated events with known outcomes; score crowd shares vs single big agent vs base rate with Brier score and calibration error. Only then can we say "accurate" or "not".

## Reproduce

```bash
# 1. Build Manyglass
cargo build --release

# 2. Start a local OpenAI-compatible server with a small GGUF model (example: llama.cpp)
llama-server -m qwen2.5-0.5b-instruct-q4_k_m.gguf --host 127.0.0.1 --port 8765 -c 2048

# 3. Run the review scenario over three seeds
for s in 1 2 3; do
  MG_LOCAL_KEY=local ./target/release/manyglass run examples/manyglass-review.json \
    --backend openai --base-url http://127.0.0.1:8765/v1 --model qwen2.5-0.5b \
    --api-key-env MG_LOCAL_KEY --seed $s --data data/eval --report eval-s$s.md
done

# 4. Export and read one run
./target/release/manyglass list --data data/eval
./target/release/manyglass export <run-id> --out run.json --data data/eval
python scripts/analyze_run.py run.json
```
