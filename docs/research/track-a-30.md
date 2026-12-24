# Track A results: scalar poll on the 30-event set

Date: 2026-12-24. Models: `llama3.2:1b`, `qwen2.5:1.5b`, `qwen2.5:3b` (Ollama), big reference `gemini-3.5-flash-lite` (provider). Dataset: `examples/events-30.json` (30 binary events; sources in `events-30.md`).

## Set-up

- Command: `manyglass score --mode poll --events examples/events-30.json --runs 1 --backend local --model <model> --big-backend provider --big-provider google --big-model gemini-3.5-flash-lite`.
- Poll mode: six personas per event, one scalar 0-100 probability for the first option each, JSON schema, clipped log-odds pool. 180 small calls per run (6 per event), 30 big calls.
- Three full crowd runs per model. Run 1 also called Gemini Flash-Lite. Runs 2-3 used the same small model as a local big placeholder to collect crowd repeats faster. The crowd prompts and scoring are identical; only the unused big-agent column differs. The big reference below is from run 1 of each model.
- Base rate: pre-event poll/market/odds reference in `events-30.json`. Mean Brier 0.402, accuracy 60.0%, log loss 0.571.

## Results

Crowd numbers are mean (range) over three runs; lower is better.

| Model / reference | Brier | Accuracy | Log loss | ECE | Fallbacks | Small calls |
|---|---:|---:|---:|---:|---:|---:|
| Base rate | 0.402 | 60.0% | 0.571 | - | - | 0 |
| Gemini 3.5 Flash-Lite (run 1, 3 runs) | 0.364 (0.362-0.367) | 66.7% (63.3-70.0) | 0.518 (0.515-0.522) | 0.035 | - | 30 |
| qwen2.5:3b | **0.490** (0.482-0.499) | 60.0% (56.7-63.3) | **0.682** (0.676-0.690) | **0.047** | 0 | 180 |
| qwen2.5:1.5b | 0.506 (0.491-0.513) | 61.1% (56.7-66.7) | 0.709 (0.687-0.723) | 0.070 | 0 | 180 |
| llama3.2:1b | 0.518 (0.466-0.546) | 54.4% (43.3-66.7) | 0.726 (0.681-0.756) | 0.080 | 0 | 180 |

- Time for 30 events: small crowd 20.6-43.8 s (warm, no model download); big agent 59.5-81.9 s including network; base free.
- Parsing was clean: zero fallbacks for all three models (180 replies each).
- Pooling the three runs per event (mean of probabilities, 18 agent draws per event) gives llama 0.511 Brier / 63.3% accuracy, qwen1.5 0.497 / 63.3%, qwen3b 0.489 / 60.0%. Pooling improves accuracy for llama and qwen1.5 but changes Brier only a little.

## Findings

1. **The 8-event llama result did not hold.** On 8 events llama3.2:1b averaged about 0.40 Brier. On 30 events it averages 0.518 (range 0.464-0.546, accuracy 43-67%). The 8-event set was too small and too easy for a noisy scalar poll.
2. **All three small models trail the base rate and the big agent on Brier.** Best small model is qwen2.5:3b at 0.490 vs base 0.402 and Gemini Flash-Lite 0.364. Gemini beats the base rate by 0.038 Brier and 6.7 points of accuracy; the small models lose 0.088-0.116 Brier to the base.
3. **Small-model accuracy can look fine while Brier is poor.** llama's first run got 66.7% accuracy but 0.466 Brier because it was confidently wrong on some events (for example the 2024 Oscars, pooled p=0.153 on Yes while the base rate was 0.97). Low ECE does not save a model that misses strong public signals.
4. **Category split (19 elections/referendums, 11 sports finals + Oscars):**

   | Model / reference | Elections Brier | Sports + Oscars Brier |
   |---|---:|---:|
   | Base rate | 0.331 | 0.525 |
   | Gemini Flash-Lite (run 1) | 0.283 | 0.498 |
   | qwen2.5:3b (pooled) | 0.402 | 0.639 |
   | qwen2.5:1.5b (pooled) | 0.524 | **0.451** |
   | llama3.2:1b (pooled) | 0.496 | 0.536 |

   - On elections, the big agent is much better than every small model; qwen2.5:3b is the best small model (0.402, close to the base 0.331).
   - On sports and the Oscars, the base rate is weak (0.525, close to a uniform 0.50 guess) because the subset has several favourites losing (Italy 2021, Chelsea 2021, South Africa 2019, Australia 2023, Chiefs twice). qwen2.5:1.5b does best there (0.451), likely because its probabilities stay close to moderate values; qwen2.5:3b is overconfident on sports upsets (0.639).
   - Read the sports subset with care: 11 events and many upsets. It shows that "close to 50" can score well on coin-flip-like sports, not that small models have election skill.
5. **Big-agent run variance is real too.** Three Gemini Flash-Lite runs gave 63.3%, 70.0% and 66.7% accuracy (Brier 0.362-0.367). Do not treat a single run's accuracy gap as stable.
6. **What this means for the product.** For factual forecasting, use a big model prior or base-rate/evidence anchor first; small scalar poll is not yet better than the base rate on 30 events. For cheap local exploration, qwen2.5:3b is the best small poll model here, with qwen2.5:1.5b close and more stable on sports. The reaction/backlash track (Track B) remains the better place for many-agent small-model simulation.

## Limits and next steps

- 30 events is still small; 3 runs per model is not enough to separate differences under about 0.03 Brier.
- Base rates are rounded references and several sports odds were de-vigged; some base rates themselves are noisy.
- Big reference is one cloud model (Gemini Flash-Lite); local 3B+ big models and other cloud models were not compared here.
- Poll mode now supports `--runs N` (PR for issue #84): N independent polls per event are averaged. Re-run Track A with `--runs 3` before treating pooled numbers as final.
- Next: add more election/referendum events and non-English events; test evidence extraction or a larger prior model; start Track B reaction cases and the JSONL exporter issues (#81, #82).
