# Track B results: 18 reaction cases, feed simulation and forks

Date: 2026-12-24. Dataset: `examples/events-track-b.json` (sources and rules in `events-track-b.md`). Issue: #81.

## Set-up

- Command: `manyglass score --events examples/events-track-b.json --mode sim --runs 1 --rounds 2 --forks --backend local --model <model> --big-backend provider --big-provider google --big-model gemini-3.5-flash-lite`.
- Each case: 6 personas, 2 rounds, 162 crowd calls per model for the baseline, plus 18 big-agent calls, plus baseline+fork replay calls for 18 forks. Model: qwen2.5:3b, qwen2.5:1.5b, llama3.2:1b (Ollama); big reference: Gemini 3.5 Flash-Lite.
- Outcome: did the company reverse, cancel or compensate within 90 days of backlash? 9 Yes, 9 No. Base rate is uniform 50/50 (Brier 0.500, accuracy 50%).
- One seed per model. Fork at round 2; expected direction is toward option 1 for a refusal fork (real outcome Yes) and toward option 2 for an apology/full-reversal fork (real outcome No).
- Wall time per model including forks: 470-515 s; report model time shows only the baseline crowd (139-176 s for 162 calls) and big agent (34-54 s for 18 calls).

## Baseline feed simulation

| Model / reference | Brier | Accuracy | Log loss | ECE | Crowd calls |
|---|---:|---:|---:|---:|---:|
| Base rate (uniform 50/50) | 0.500 | 50.0% | 0.693 | - | - |
| Gemini 3.5 Flash-Lite (big agent) | **0.010** | **100.0% (18/18)** | **0.060** | 0.057 | 18 |
| llama3.2:1b | 0.476 | 66.7% (12/18) | 0.669 | 0.031 | 162 |
| qwen2.5:1.5b | 0.522 | 50.0% (9/18) | 0.716 | 0.034 | 162 |
| qwen2.5:3b | 0.500 | 50.0% (9/18) | 0.693 | 0.000 | 162 |

Category split (Brier / accuracy):

| Model | Pricing (8) | PR crisis (6) | Product launch (4) |
|---|---:|---:|---:|
| llama3.2:1b | **0.410 / 88%** | **0.497 / 67%** | 0.577 / 25% |
| qwen2.5:1.5b | 0.514 / 62% | 0.504 / 50% | **0.566 / 25%** |
| qwen2.5:3b | 0.500 / 75% | 0.500 / 33% | 0.500 / 25% |

## Counterfactual forks

| Model | Direction hits | Mean shift in expected direction | Mean absolute shift |
|---|---:|---:|---:|
| qwen2.5:3b | 11/18 (61%) | +0.88 | 2.75 |
| qwen2.5:1.5b | 11/18 (61%) | +0.46 | 3.03 |
| llama3.2:1b | 8/18 (44%) | -0.79 | 4.40 |

Fork hits by category:

| Model | Pricing (8) | PR crisis (6) | Product launch (4) |
|---|---:|---:|---:|
| qwen2.5:3b | 4/8 (mean +0.28) | 4/6 (+0.85) | 3/4 (+2.12) |
| qwen2.5:1.5b | 6/8 (+1.89) | 2/6 (-1.95) | 3/4 (+1.19) |
| llama3.2:1b | 2/8 (-2.71) | 3/6 (+0.86) | 3/4 (+0.59) |

## Findings

1. **The famous cases leak into model memory.** Gemini Flash-Lite put high probability on the real outcome for all 18 cases (Brier 0.010, 18/18, no parse fallbacks). No blind test can come from these well-known cases; the result is evidence of memorisation, not forecasting skill. llama3.2:1b's 0.476 Brier also may partly come from memory; read Track B baseline numbers with that warning.
2. **qwen2.5:3b failed the cold start.** Its baseline feed stayed at 0 posts and mean view 50.0 for every event; agents chose `ignore` every turn. One reply said the scenario was from 2011 and "not relevant to the current situation." The prompt does not tell the agent to act as a person living at that date, and an empty feed gives cautious models no reason to post. Its Brier 0.500 / ECE 0.000 is a cold-start failure, not a calibrated 50/50 forecast. Its fork moves are real reactions to the injected event only.
3. **qwen2.5:1.5b is slightly worse than guessing on the baseline** (0.522 Brier, 50% accuracy). It is underconfident and misses reversals: unity-runtime-fee p(Yes)=0.38 (outcome Yes), rtx4080 p=0.44, helldivers p=0.44, battlefront p=0.45.
4. **llama3.2:1b is the best small baseline here** (0.476 Brier, 66.7% accuracy, 12/18), mostly from pricing cases (0.410, 88%). It is weak on product launches (0.577, 25%): dnd-ogl p(Yes)=0.39, rtx4080 p=0.40, xbox-one p=0.41, netflix-qwikster p=0.43, all against real reversals.
5. **Forks are unreliable and often point the wrong way.** llama moves the wrong way on 10 of 18 cases, including large inversions: with a refusal fork on Xbox One DRM it moves +10.5 (expected negative); with an apology/reversal fork on Game Pass price it moves -11.0 (expected positive); same -11.0 on the Nintendo Expansion Pack. qwen2.5:1.5b moves positive on refusal forks for fallout76, apple and rtx4080 (+5.0, +5.4, +7.2). qwen2.5:3b gets all 9 refusal forks right but 7 of 9 apology forks move negative instead of positive.
6. **The fork text itself may bias direction.** Every fork starts with "Counterfactual:" and source "Counterfactual announcement". Small models may treat a hypothetical or an apology as bad news, or copy the framing. The benchmark tests direction of change, not the size or calibration; wording ablations are needed before trusting fork results.
7. **Big-agent reference is unusable on this set** because of leakage (point 1). On Track A, Gemini beat the base rate by 0.038 Brier; here it beats it by 0.490, which is too good to be honest.

## Limits and next steps

- 18 cases, 1 seed, 2 rounds, 6 personas: differences under about 0.05 Brier are noise.
- Outcomes are a simplified 90-day binary label; partial responses (Unity rollback, WhatsApp delay) are counted as Yes/No by rule, and sources are in `events-track-b.md`.
- Each case has a 4-entity, 5-relation knowledge map with real facts, but no graph view in the UI or report yet.
- Next: add a cold-start feed hint or optional seeded first post and a "living at that date" instruction (#86); build obscured or post-cutoff Track B cases to reduce memorisation (#87); render entity/relation maps as a graph (#88); rerun with 3 seeds and fork-wording ablations.
