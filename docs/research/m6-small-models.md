# M6 small-model experiments: what helps and what does not

This note records the small-model prediction experiments for milestone M6 (prediction quality). The goal is not a pretty simulation; it is a forecast that scores better, or at least gets close to a bigger model, on dated events with known outcomes.

## Set-up

- Machine: Windows 11, RTX 4060 Laptop (8 GB VRAM), Ollama 0.40.21.
- Models: `qwen2.5:0.5b`, `qwen3:0.6b`, `llama3.2:1b`, `qwen2.5:1.5b`, `gemma3:1b`, `qwen2.5:3b`.
- Local calls use structured output (action JSON schema) and `reasoning_effort: none` for qwen3 (PR #72).
- Benchmark: `examples/events-2026.json`, eight binary 2026 events with known outcomes, balanced starting views and mixed outcome sides. Sources and limits are in `events-2026.md`.
- Big-agent baseline: one prompt per event to `gemini-3.5-flash-lite` through the provider backend, scored with `--big-backend provider --big-provider google --big-model gemini-3.5-flash-lite`.
- Scoring: graded crowd probability from final mean view (PR #75), multiclass Brier, log loss, top-choice accuracy, ECE. Base rate is the pre-event poll or market reference from the event set.

## 1. Prompt changes alone are fragile

We tried a verbose prompt on `harbor-fees` (2 rounds, seeds 1-2): new system prompt, an explicit `VIEW SCALE` line, "stay in character", anti-echo rules, and "change your view by only 0 to 3 points".

- qwen3:0.6b flipped from negative drift (delta sums -37/-80) to strong positive drift (+119/+161); final mean 48.8 -> 58.7/62.2, mostly replies.
- qwen2.5:0.5b delta sum +41/+35 (was negative), echo share 0.81/0.89 (still high).
- llama3.2:1b delta sum -30/-7, final 46.3/48.2 (small drift, 0-15% ignored).
- Direct single-call A/B showed the sign and size of deltas flip with small wording changes: "0 to 3 points" made all tested models positive. Ollama does not reliably enforce JSON-schema numeric limits (qwen3 returned delta 45; gemma returned 15-25).
- The verbose prompt was reverted. Prompt wording alone does not fix weak-model bias; engine-level constraints and aggregation are safer. Issue #73 stays open for a grounded stance signal.

## 2. Feed simulation on the clean 2026 set (1 seed, 3 rounds, 6 agents)

Each model: 16 turns per event (128 calls over 8 events) plus one big-agent call per event. Lower Brier and log loss are better.

| Model | Brier | Log loss | Accuracy | ECE | Crowd calls | Crowd time |
|---|---:|---:|---:|---:|---:|---:|
| qwen2.5:0.5b | 0.619 | 0.816 | 38% (3/8) | 0.186 | 128 | 91 s |
| qwen3:0.6b | 0.546 | 0.741 | 50% (4/8) | 0.033 | 128 | 141 s |
| llama3.2:1b | 0.543 | 0.739 | 38% (3/8) | 0.117 | 128 | 165 s |
| gemma3:1b | 0.494 | 0.688 | 50% (4/8) | 0.000 | 128 | 111 s |
| qwen2.5:1.5b | 0.481 | 0.678 | 50% (4/8) | 0.043 | 128 | 136 s |
| qwen2.5:3b | 0.493 | 0.676 | 50% (4/8) | 0.000 | 128 | 105 s |
| Single big agent (Gemini 3.5 Flash-Lite) | 0.300-0.314 | 0.46-0.48 | 62% (5/8) | - | 8 | 11-12 s |
| Base rate (polls/markets) | 0.282 | 0.441 | 75% (6/8) | - | - | - |

What the table says:

- All small models are far from the big agent and the base rate on these factual questions. A uniform 50/50 guess gets Brier 0.500, so most small crowd runs are no better than (or slightly worse than) guessing.
- The best small model is 1.5B at 0.481; 3B is not better (0.493). More parameters help only a little on this setup.
- Small crowd probabilities stay near 50% (typical outcome probability 0.33-0.67), so the crowd is underconfident and misses the strong evidence in the context (for example the US House event has a 94% Democratic market price, but small crowds put only about 0.60-0.67 on the Democrats).
- Calls and time: 128 small calls take 91-165 s per 8 events (11-21 s/event); the single big call takes 1.4 s/event. A 3-round, 6-agent simulation costs about 16 small calls per event.

## 3. Three-model ensemble of simulations

Averaging the per-event probabilities of qwen3:0.6b, qwen2.5:0.5b and llama3.2:1b (mean, median or log-odds) gave Brier 0.562-0.574, accuracy 38%. That is worse than the best single model (llama 0.543) and the same as the average model. The biases of these small models did not cancel in a useful way on eight events.

## 4. List-based independent agent poll (`score --mode poll`, first version)

The first poll version asked each of the six agents once for an option probability list (JSON schema, persona line, no feed) and pooled valid answers with a clipped log-odds mean (clamp 0.02-0.98). Calls: 48 per 8 events (6 per event), 11-27 s of model time. Section 5 replaces this with a scalar 0-100 prompt for two-option events.

| Model | List poll Brier | List poll log loss | List poll accuracy | List poll ECE | Parse fallbacks |
|---|---:|---:|---:|---:|---:|
| qwen2.5:0.5b | 0.837 | 1.281 | 38% (3/8) | 0.381 | 0 |
| qwen3:0.6b | 0.818 | 1.080 | 38% (3/8) | 0.374 | 0 |
| llama3.2:1b | 0.570 | 0.769 | 50% (4/8) | 0.243 | 0 |
| gemma3:1b | 0.607 | 0.813 | 38% (3/8) | 0.239 | 0 |
| qwen2.5:1.5b | 0.556 | 0.738 | 38% (3/8) | 0.148 | 0 |
| qwen2.5:3b | 0.391 | 0.558 | 62% (5/8) | 0.108 | 0 |

- The poll is cheaper (6 calls/event vs 16) and works with structured output (zero parse fallbacks), but for models up to 1.5B it is worse than the feed simulation and overconfident: qwen3 poll Brier 0.818 with ECE 0.374. For example, qwen3's poll puts 84% on Spain but only 44% on Democrats winning the House, 23% on the SNP winning the most seats and 19% on National winning the most seats, against clear context.
- Shrinking poll log-odds toward 0.5 with a fixed factor only helps if it reaches factor 0 (uniform): for every tested model up to 1.5B, the best shrinkage factor on this set is 0, i.e. the poll ranking has no skill above a coin flip. Do not calibrate on these eight events; the honest read is that sub-2B models do not extract numeric evidence from the scenario text.
- qwen2.5:3b is the exception: poll Brier 0.391, accuracy 62% (5/8), close to (but still worse than) the big agent and base rate. A 3B model can use explicit polls/markets in the context when asked for one probability per agent; smaller models do not.

### Single-prompt fallback check (plain prompt, no schema)

Calling the big-agent prompt once per event without a JSON schema gave parse fallbacks for most small models: qwen3 6/8, llama 8/8, gemma 4/8, qwen2.5:0.5b 1/8, 1.5b 2/8, 3b 1/8. The few parsed answers were still poor (Brier 0.50-0.87). Structured output is necessary for small models, and even with it the numbers need checking.

## 5. Scalar single-number forecast (one 0-100 probability per agent)

Because a probability list may be hard for small models, we tested a binary scalar prompt: each agent gives one number from 0 to 100 for the first option; the second option gets `1 - p`. The prompt names the target option, asks for JSON `{"probability": N}`, and tells the model to use numbers, polls, odds or forecasts in the context. We tested one single prompt and six persona prompts per event, pooling with mean, median, or clipped log-odds; 4 independent runs for llama3.2:1b.

| Model | Persona mean Brier / acc | Persona median Brier / acc | Persona log-odds Brier / acc |
|---|---:|---:|---:|
| qwen3:0.6b | 0.811 / 38% | 0.844 / 38% | 0.835 / 38% |
| qwen2.5:0.5b | 0.550 / 50% | 0.492 / 50% | 0.573 / 38% |
| llama3.2:1b (run 1) | 0.352 / 75% | 0.363 / 62% | 0.339 / 75% |
| llama3.2:1b (run 2) | 0.442 / 50% | 0.506 / 50% | 0.431 / 62% |
| llama3.2:1b (run 3) | 0.422 / 75% | 0.539 / 38% | 0.406 / 75% |
| llama3.2:1b (run 4) | 0.421 / 50% | 0.441 / 50% | 0.409 / 62% |
| gemma3:1b | 0.750 / 38% | 0.750 / 38% | 0.750 / 38% |
| qwen2.5:1.5b | 0.505 / 38% | 0.541 / 62% | 0.525 / 38% |
| qwen2.5:3b | 0.408 / 50% | 0.408 / 62% | 0.409 / 50% |

- Scalar formatting alone does not fix the tiny models: qwen3:0.6b, gemma3:1b and qwen2.5:1.5b stay near or worse than guessing.
- **llama3.2:1b is a clear exception.** Its four persona-pooled runs average about 0.40 Brier (log-odds mean 0.396; range 0.339-0.431) and 69% accuracy (range 62-75%). That beats its feed simulation (0.543 Brier, 38%) and its list poll (0.570 Brier, 50%), and is in the same range as the single Flash-Lite call (0.30-0.314 Brier, 62% accuracy; llama's accuracy is actually higher, Brier slightly worse). It still trails the base rate (0.282 Brier, 75%).
- llama's raw answers are coarse (0.2, 0.6, 0.75, 0.85), so six personas act like six noisy votes and pooling cuts variance. Its misses are the two near-coin-flip events (Brazil runoff, New Zealand seats); it gets the strong-prior events (World Cup, Virginia, Thailand, US House, US Senate, Scotland) on the right side.
- We changed `score --mode poll` to use the scalar prompt for two-option events (0-100 for the first option; schema `{"probability": N}`) and keep the list prompt for three or more options. Through the Rust CLI, llama3.2:1b gave three runs: 0.442 Brier / 62% / ECE 0.040 / 16.5 s cold; 0.349 / 75% / ECE 0.152 / 7.3 s; 0.442 / 62% / ECE 0.030 / 7.5 s. Mean 0.411 Brier, 66% accuracy, 0 fallbacks. That is a clear gain over the old list poll (0.570 Brier, 50%).
- Rust CLI scalar poll on other models: qwen2.5:3b 0.411 Brier, 62%, ECE 0.055, 12.1 s; qwen2.5:0.5b 0.588, 38%, 7.8 s; qwen3:0.6b 0.829, 38%, 13.8 s. Scalar helps qwen2.5:3b stay near its list poll (0.391) and helps qwen2.5:0.5b from 0.837 to 0.588, but only llama3.2:1b gets close to the big-agent range.
- Six-agent scalar poll is cheaper than simulation: 6 calls/event vs 16 calls/event for 3 rounds x 6 agents, and about 7-8 s warm vs 165 s model time for 8 events on llama. This makes it a strong default diagnostic and hybrid component.
- **Evidence-first schema is a negative result for llama3.2:1b.** Adding an `evidence` string field ("copy the strongest number, poll or odds from the context") to the scalar schema made it much worse in a 2-rep Python test: rep 0 mean 0.640 / median 0.726 / log-odds 0.656 Brier, accuracy 50%; rep 1 mean 0.583 / median 0.667 / log-odds 0.583, accuracy 50% (vs mean 0.405 over four runs with the minimal scalar schema). Keep the poll schema minimal; a quoted evidence field is not a free grounding aid for a 1B model.

## 6. Mechanism checks and prior-anchored feed ablation

### Scalar poll mechanism (llama3.2:1b, Python, 6 agents/event)

| Variant | Mean Brier / acc | Log-odds Brier / acc |
|---|---:|---:|
| Six identical neutral agents, temp 0.3 | 0.506 / 50% | 0.504 / 50% |
| Six personas, temp 0.0 | 0.396 / 62% | 0.390 / 62% |
| Six personas, temp 0.3 | 0.405 mean over 4 runs | 0.396 mean / 69% |
| Six personas, temp 0.7 | 0.553 / 38% | 0.558 / 38% |

Persona diversity drives the gain: six independent samples of one neutral agent stay at Brier 0.50. The persona answers are coarse but mostly land on the right side for strong-prior events. Temperature 0.3 (current CLI value) and 0.0 are close; 0.7 is too noisy.

### Prior-anchored feed simulation (llama3.2:1b, 3 rounds x 6 agents)

We made a copy of `events-2026` where each agent starts near the base-rate mean (offsets -4 to +4 view points). This is an ablation of "good prior + crowd feed", not a pure crowd score: the starting stances already contain the poll/market information.

| Set-up | Brier | Accuracy |
|---|---:|---:|
| Base rate only (starting prior) | 0.282 | 75% (6/8) |
| Prior-anchored feed simulation | 0.408 | 75% (6/8) |
| Neutral-start feed simulation | 0.543 | 38% (3/8) |

The anchored feed keeps the right side on strong-prior events and matches the base accuracy, but it drifts a lot on close events and toward the middle on some strong ones:

- World Cup: 57.5% Spain at start -> 61% Spain.
- Virginia: 52% Yes -> 64% Yes.
- Thailand: 63.4% Yes -> 52% Yes.
- Brazil runoff: 51% Flavio -> 63% Flavio (outcome Lula).
- US House: 94% Dem -> 98% Dem; US Senate: 76.5% Dem -> 57% Dem; Scotland: 88% SNP -> 68% SNP.
- New Zealand seats: 50% -> 67% Labour (outcome National).

An offline log-odds blend of the final crowd with the starting prior gives Brier 0.411 at weight 1.0 (final only), 0.370 at 0.75, 0.335 at 0.5, 0.306 at 0.25, and 0.282 at 0.0 (prior only). The best weight is 0. The gain in the anchored run comes from the starting prior, not from feed drift. On toss-up events the feed amplified a wrong side (Brazil, New Zealand seats), and on US Senate and Scotland it pulled strong priors back toward 50.

Practical read: set scenario starting stances near your pre-event prior when you run small models. Do not expect feed drift to add information beyond that prior on factual questions; use the scalar poll or a bigger model for the numbers.

## 7. Findings and recommendations

1. **Small models can run the mechanics, but they cannot yet forecast factual election questions.** They parse actions, follow schemas and run quickly; their numeric forecasts are close to noise until about 3B, and even 3B trails a single Flash-Lite call and the base rate.
2. **Neutral-start simulation is safer than the old list poll for sub-2B models, but the scalar persona poll beats simulation for llama3.2:1b** (0.40 vs 0.543 Brier). Near-50% neutral simulation is not skill; the scalar poll gain comes from diverse personas voting on a minimal grounded prompt.
3. **The single big agent is the current accuracy anchor** (Brier ~0.30, 62%, 1 call per event). For prediction quality, use a bigger model (local 3B+ or cloud) for the forecast prior, and use small models for the many-agent reaction texture, counterfactual forks and what-if exploration.
4. **Do not judge small models by pretty text.** Echo share stayed 0.81-0.89 for qwen2.5:0.5b even after anti-echo prompt wording, and the prompt rewrite caused more bias. Keep objective metrics (ignore rate, echo share, delta bias, Brier/log loss/ECE).
5. **A scalar 0-100 poll is the first real small-model gain on this set, but only for llama3.2:1b.** With personas and log-odds pooling it gets about 0.40 Brier and 69% accuracy in 6 calls/event, far better than its feed simulation (0.543). It does not help qwen3/gemma/1.5b. Do not assume one prompt works across models; benchmark per model.
6. **Blending small crowd probabilities with the base rate gives no gain on these eight events.** Fitting a log-odds blend weight `alpha` on neutral-start feed runs puts the best `alpha` at 0.00 for every model, and the prior-anchored run also picks 0.00. On this set the small crowd adds no information over the poll/market prior; it needs a different mechanism or better evidence handling before it can improve a strong prior.
7. **Starting stances matter more than extra rounds for small models.** Anchoring starts near a good prior moves llama3.2:1b from 0.543 to 0.408 Brier and from 38% to 75% accuracy, matching the base rate's picks. The drift itself is noise on this set: keep the prior and do not let feed rounds move close events far.
8. **Next experiments** (highest value first):
   - Repeat llama3.2:1b scalar poll across seeds and a larger event set (30+) to confirm the ~0.40 Brier gain; try other instruction-tuned 1B models (e.g., Qwen2.5-Instruct vs base, SmolLM2, Phi-1.5) with the same scalar prompt.
   - Try the scalar prompt with a **mix of agent personas plus a neutral/factual persona** and temperature sweeps; check whether llama's coarse answers are stable or prompt-lucky.
   - Combine the scalar poll with the feed simulation (for example, use the poll to set starting views or to blend with the final crowd) and score on Brier, not on drift alone.
   - Hybrid: extract an explicit pre-event prior from the context (or let the scenario author give one), start crowd views near it, and measure whether small-model feed dynamics add or subtract skill.
   - A grounded stance signal (agree/disagree or 3-class direction) with a tighter per-turn cap, measured on Brier instead of only drift.
   - Calibrated log-odds pooling of the big agent and a small crowd, and a bigger event set (30+ events) with both easy and hard questions before trusting any difference under 0.03 Brier.
   - Reaction scenarios with known public-reaction outcomes, where the crowd mechanism is the main object rather than a factual forecast.
