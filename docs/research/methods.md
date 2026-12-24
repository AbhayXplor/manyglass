# Crowd methods review (M2)

Goal: make Manyglass output less noisy and less random than a single LLM call per agent, while keeping the engine small, deterministic, and easy to explain. This note lists what we found in the literature and in similar open-source projects, and what we plan to change.

## What Manyglass does today (before this review)

- Each round every active agent sees up to 3 feed items (followed authors first, then newest).
- A small model picks one action and a view change (`delta` from -15 to +15).
- Stance is updated only by the model's `delta`. Likes, replies, and reposts do not move the author or reader toward each other.
- Influence grows with cumulative reach (`base + 4 * sqrt(reach)`).
- Outcome is a bucket of the final mean view over the option list. One seed = one sample.

Weak points:

1. The model's `delta` is the only force on a stance. A like on a post from the other side can still move the liker away. That is not how social influence works.
2. Feed order is recency and follows only. Likes do not change what others see, so there is no popularity feedback.
3. Reach is cumulative and never decays. An agent who was loud in round 1 keeps high influence to the end.
4. Small models often cut JSON off in the middle of `text` (field order and token limit), and the action is lost as `ignore`. Measured on Qwen2.5-0.5B: see `docs/research/m2-real-run.md`.

## What we found

| Source | Idea | Use in Manyglass |
|---|---|---|
| DeGroot (1974), Friedkin–Johnsen (1990), Deffuant–Weisbuch (2000) — survey: <https://arxiv.org/html/2004.05286v3> | Stance moves toward the people you listen to; bounded confidence limits persuasion by very distant views (`g(d) = exp(-d^2 / 2 sigma^2)`); an anchor term keeps agents tied to their starting view. | Add a social pull toward the author of a post an agent liked, replied to, or reposted. Weight by author influence and by a bounded-confidence factor. Keep the model delta as a separate term. |
| Social judgment theory — <http://jasss.soc.surrey.ac.uk/20/4/2.html> | Accept, non-commit, reject zones. Distant views can cause a boomerang effect. | Keep contrast/boomerang as an opt-in idea, not default. Default only assimilation inside the confidence radius. |
| OASIS (camel-ai) — <https://arxiv.org/html/2411.11581v5>, <https://docs.oasis.camel-ai.org/key_modules/recommendation_system> | RecSys score `RFS`: recency, follower reach, interest similarity. Separate time engine with per-user activity. Reddit hot score. | Rank feed items by follow bonus, popularity, similarity to the reader, and recency. Reserve some slots for diversity. |
| OASIS repo — <https://github.com/camel-ai/oasis> | Clear split between environment, recommender, agents, time engine, and inference. | We keep this split in `prompt.rs` (feed selection) and `engine.rs` (update rules). |
| MiroFish / MiroShark — <https://github.com/666ghj/mirofish>, <https://github.com/MiroShark/MiroShark> | OASIS-based pipeline and round-by-round belief updates. We found no stable published formula for stance updates or feed ranking. | Borrow architecture ideas, not unverified formulas. |
| ICWSM recommender/echo-chamber study — <https://ojs.aaai.org/index.php/ICWSM/article/download/19275/19047/23288> | Echo-chamber strength depends heavily on initial homophily; effects are not automatic. | Similarity is a tunable weight, not hard-coded. |
| Hawkes / heavy-tailed activity — <https://dl.acm.org/doi/10.1145/3064884>, <https://ojs.aaai.org/index.php/ICWSM/article/view/14717> | Bursty activity in real feeds. | Later: lognormal or Hawkes activity. M2 keeps simple per-agent activity. |
| Temperature scaling, Brier, ECE — <https://proceedings.mlr.press/v70/guo17a/guo17a.pdf>, <https://proceedings.neurips.cc/paper_files/paper/2022/file/3915a87ddac8e8c2f23dbabbcee6eec9-Paper-Conference.pdf>, <https://arxiv.org/html/1904.01685> | Calibrate probabilities on held-out data; score with Brier and reliability/ECE; always compare to a base rate. | M3 aggregates seeds into outcome shares with uncertainty. M4 scores against real events and the base rate. |

## Changes planned for this cycle

1. **Lenient action parsing** (`prompt.rs`): if the JSON object is cut off, recover `action`, `target`, `delta`, and `why` from the text instead of dropping the whole turn as `ignore`. Move `text` to the end of the JSON template and lower the word limit, so small models finish the key fields before running out of tokens.
2. **Social pull with bounded confidence** (`engine.rs`):
   `stance' = clip(stance + model_delta + mu * influence_author/100 * confidence(diff) * (author_stance - stance))`
   with `mu` about 0.25, `confidence(diff) = exp(-diff^2 / (2 * sigma^2))`, `sigma` about 30. Only on like, reply, and repost (engagement), not on posting.
3. **Exposure ranking** (`prompt.rs`): score feed candidates by `2.0 * follows + 0.6 * ln(1 + likes) + 0.8 * similarity + 0.3 * recency`; keep up to 3 items and at least one item from outside the agent's follow circle when one exists.
4. **Influence with decay** (`engine.rs`): decay reach each round (`reach *= 0.8`) so influence tracks recent attention instead of lifetime reach. Keep a floor at the base influence.
5. **Target fallback** (`engine.rs`): a like, reply, or repost with `target: null` reacts to the newest feed item. An explicit unknown target id is still a miss. Found in the first real run: 56 of 79 turns were dropped for `missing target`.
6. **Multi-seed shares** (`summary.rs`): aggregate N seeds into outcome shares and mean-view spread (PR #18).

## Results

Measured on a real 0.5B model before and after these changes: see [m2-real-run.md](m2-real-run.md). Short version: ignored turns fell from 82.3% to 14.8–23.8%, dead agents fell from 6 of 12 to 0, and three seeds gave final means 48.6, 57.7, and 66.2 (same outcome bucket, wide spread).

## Structured output for tiny models (added after the browser live check)

Small models (SmolLM2-360M) echoed prompt placeholders (`max 15 words`) and produced `no json` / `bad json` replies. A review of a suggestion from Gemini led to these sources:

| Source | Idea | Use in Manyglass |
|---|---|---|
| WebLLM 0.2.89 API docs — <https://webllm.mlc.ai/docs/user/api_reference.html> | `response_format` supports JSON mode, JSON schema, and EBNF grammar (grammar-constrained decoding via xgrammar). | Send `{ type: "json_object", schema }` with every browser worker job. |
| WebLLM JSON schema example — <https://github.com/mlc-ai/web-llm/blob/main/examples/json-schema/src/json_schema.ts> | Schema is passed as a JSON string; most WebLLM models support grammar. | Build the action schema per prompt in core and pass it as a string. |

DYOR notes:

- The claim that prompt JSON templates cause placeholder echo matches what the SmolLM2-360M live run showed. Removing the template and listing keys in words fixed the echoes.
- Grammar-constrained decoding fixes the output shape and types, not the model's choices or text quality. It cannot enforce "reply needs a valid target" by itself unless the target is constrained; we do that by listing the visible feed ids in the per-prompt schema.
- QLoRA fine-tuning of a tiny model is plausible for better text, but it is a training project, not a runtime fix. Not done.
- Damped model deltas (`MODEL_DELTA_SCALE = 0.5`) and `SelfConsistent<M>` (`run --samples N`) were added in PR #26 and PR #28. Real-model before/after numbers are still open.

Still open: real-model re-measure of damped deltas and self-consistency; browser 1B check on a stronger GPU; a real-model scoring run with enough seeds and events to say something about accuracy.

## Many runs, fork, chat, and scoring (M3–M4 design review)

We compared methods from forecasting and evaluation practice before building M3 and M4:

| Question | Options compared | Choice in Manyglass | Why |
|---|---|---|---|
| Interval for a share from N seeds | Normal (Wald) interval vs Wilson score interval | Wilson 95% interval (`wilson_share_interval`) | With 3–10 seeds and shares near 0% or 100%, the normal interval goes outside 0..1 or collapses to zero width. Wilson stays inside and gives non-zero width at 0/10 and 10/10. |
| Score for ordered outcome options | Brier (multiclass sum) vs log loss vs ranking | Multiclass Brier `sum((p-y)^2)` plus log loss with a 0.001 floor | Brier is bounded (0 to 2), easy to read, and used widely in forecasting benchmarks. Log loss punishes confident wrong answers harder; the floor keeps 0% predictions finite. Both are reported, plus top-choice accuracy. |
| Skill vs baseline | Raw score only vs skill score | Brier skill score `1 - Brier / Brier_base` | A raw Brier score means little without a reference. The base rate is a fixed pre-event reference (polls, odds, or uniform). Skill is positive when the model beats it. |
| Probability calibration | ECE alone vs reliability table | 5 equal-width bins pooled over events and options, with ECE shown next to them | ECE hides where the miscalibration is and is noisy with few predictions. The table shows bin counts; the report warns that bins are coarse with few events. |
| Big-model baseline | Compare crowd with published numbers vs same-question prompt | One plain prompt per event on the same event set, lenient JSON probability parser, uniform fallback flagged | Paired comparison on the same questions removes question difficulty as a confound. The fallback flag prevents a parse failure from silently looking like a real 50/50 forecast. |
| Independence of seeds | Treat N seeds as N independent events | Report every metric per event and say that seeds are not independent events | Seeds vary model sampling and agent order only. They do not add new information about the world, so confidence should come from more events. |
| Fork comparison | Re-run with a new random seed vs matched seed with one injected event | Matched seed, one synthetic event at round K, compare timelines and agent shifts | Same seed makes rounds before K identical by construction, so the gap after K is attributable to the event plus sampling noise. One baseline/fork pair is still one sample. |
| Chat grounding | Let the agent speak freely with the full feed vs only its own trace | Persona, view, own posts and actions, injected events, chat history; explicit "this is a simulation, not a real person" and "say you do not know" | Post-hoc agents answer better when grounded in their own record. Excluding other agents' posts limits invention and keeps answers checkable against the stored run. |
| Cost and time | Ignore cost vs count calls/tokens/time | CountingModel per side (crowd vs big agent), approximate tokens as chars/4, optional USD prices | The trade-off between N small-model calls and 1 big-model call is the point of the project; the report shows calls, time, and cost per event. |

Known limits of the M3–M4 design:

- The crowd's "probability" is the share of seeds that land in each outcome bucket. It is a frequency, not a calibrated belief, and the mapping from mean view to outcome bucket is a simple ordered rule.
- Bins and ECE pooled over 4 events and 2 options are tiny samples (8 points). Treat the calibration table as a debugging aid, not proof.
- The base rates in `examples/events.json` are rough pre-event references written by hand, not a systematic forecast dataset.
- With one seed per event, the crowd forecast is 0% or 100% on every option. Use several seeds before reading scores.
- SmolLM2-360M answers chat and probability prompts poorly (see `v1-live-checks.md`); use a stronger model for chat and the big-agent baseline.

References for this section: Brier (1950), *Verification of forecasts expressed in terms of probability*, Monthly Weather Review; Wilson (1927), *Probable inference, the law of succession, and statistical inference*, JASA; Murphy (1988), *Skill scores based on the mean square error and their relationships to the correlation coefficient*; Guo et al. (2017), *On calibration of modern neural networks* (linked above).

## What to measure

- JSON parse failure rate and recovered actions on the real 0.5B model.
- Stance dispersion and drift across seeds (identical seeds must remain bit-identical).
- Does any seed stay unchanged from start to finish ("dead crowd")?
- Later (M4): Brier score and calibration vs base rate and vs a single big model.
