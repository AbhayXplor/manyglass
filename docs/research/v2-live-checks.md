# V2 live checks: Gemini Flash-Lite, local Ollama model, desktop smoke

This page records what was run with real cloud and local models after the V2 changes (desktop shell, local model backend, Google backend hardening). Numbers are observations from single checks, not benchmark claims.

## Environment

- Windows 11, release build of `manyglass` and `manyglass-desktop`.
- Cloud model: Google **gemini-3.5-flash-lite** (and one attempt with **gemini-3.8-flash**) through the native Google backend, using `GEMINI_API_KEY` from the user's global environment. The key was stored only in a temporary data folder and never printed or committed.
- Free-tier limits shown in the AI Studio rate-limit view for this project (used / limit):

  | Model | RPM | TPM | RPD |
  |---|---:|---:|---:|
  | Gemini 3.8 Flash | 1 / 5 | 2.45K / 250K | 1 / 20 |
  | Gemini 3.5 Flash Lite | 1 / 15 | 2.34K / 250K | 1 / 500 |

- Local model: Ollama 0.40.21 on `127.0.0.1:11434`, model `qwen2.5:0.5b` (about 0.4 GB), pulled for this check.
- Desktop shell: `manyglass-desktop` on WebView2 (Edge 159 runtime) in the preview desktop.
- The scripted test backend was not used for any number below.

## 1. Gemini 3.5 Flash-Lite: crowd run, chat, fork, score

### Crowd run (`harbor-fees`, 12 agents, 2 rounds, seed 1)

Command: `manyglass run examples/harbor-fees.json --backend provider --provider google --model gemini-3.5-flash-lite --seed 1 --rounds 2`.

- Exit 0 in **91 s** (about 4.5 s per prompt, in line with the 15 RPM limit).
- 20 actions over 2 rounds (11 + 9), 20 posts. Final mean view 46.6 (start 48.8); timeline 48.8 -> 47.8 -> 46.6. Outcome "Mixed and divided".
- Quotes were relevant and grounded, for example Ben: "Elif makes a really fair point. We need to see actual exemptions or support for essential workers before backing this fully."
- Structured output (`responseFormat` with `APPLICATION_JSON` and the per-prompt action schema) was accepted and returned valid JSON on every turn.
- Retries on 429/5xx did not surface errors; the run completed on the first attempt sequence.

### Chat (`--agent Nora`)

Question: "What did you think of the fee proposal, and what convinced you?"

- Exit 0 in **2 s**. Reply: "As a reporter for the harbor weekly, I focused on how commuters and local shops would be affected by the lack of practical transit alternatives. Hearing stories from essential workers like Mara convinced me that the council severely underestimated the impact, shifting my view toward a more negative backlash."
- Grounded in the run's record (own group, own actions, other agents' posts as seen in the feed) and in character.

### Fork (inject event at round 2)

Event: "The council announces a one-week pause and a cheaper resident pass." (source: City alert).

- Exit 0 in **94 s**. Fork saved as `r-32e4f51bc945`.
- Outcome unchanged ("Mixed and divided"); final mean view 46.6 -> 48.8 (+2.2). Largest gap 2.2 points at round 2.
- Timeline: round 0 +0.0, round 1 +0.6 (the same injected event is visible from round 2 onward; the small round-1 gap is model sampling noise on the rerun), round 2 +2.2.
- Agents that moved most: Ben (residents) 50.6 -> 59.2 (+8.6), Nora (local media) 41.9 -> 47.7 (+5.8), Omar (commuters) 30.7 -> 36.0 (+5.3), Diego (city council) 81.0 -> 77.8 (-3.1).
- One pair is one sample; the report says so.

### Scoring (`examples/events.json`, 4 events, 1 seed per event, 2 rounds)

Command: `manyglass score --events examples/events.json --runs 1 --rounds 2 --backend provider --provider google --model gemini-3.5-flash-lite --report ... --price-in 0.1 --price-out 0.4`.

- Exit 0; CLI total **190 s**. Crowd calls 48 (12 per event) in 183.2 s; big-agent calls 4 in 6.0 s. Cost with the example prices ($0.10 / $0.40 per 1M tokens) was $0.0027 crowd and $0.0001 big agent; the prices were chosen to exercise the cost fields, not Gemini's real prices.
- Headline numbers:

  | Metric | Crowd (1 seed) | Single big agent | Base rate |
  |---|---:|---:|---:|
  | Brier score | 0.000 | 0.296 | 0.306 |
  | Log loss | 0.000 | 0.433 | 0.459 |
  | Top-choice accuracy | 100% (4/4) | 75% (3/4) | 50% (2/4) |
  | Brier skill vs base | +100.0% | +33.6% | - |

- Per event: brexit-2016 (crowd Leave, big Remain 55/45), uk-ge-2024 (both Labour; big 1/99), wc-2022-final (both Argentina; big 49/51), ucl-2023-final (both Manchester City; big 22/78). All four big-agent probability replies parsed; no fallback flags.
- Calibration: crowd ECE 0.000 over 8 predictions (only bins 0-20% and 80-100% used); big agent ECE 0.058.
- **Read this carefully:** with one seed, the crowd probability is always 0% or 100% on every option, so a single correct pick gives Brier 0. The four events are small hand-written scenarios. This shows the full path works with a real cloud model and that the big-agent baseline now answers in the right shape. It says nothing reliable about forecasting skill yet. A meaningful score needs many dated events and several seeds per event.

## 2. Gemini 3.8 Flash attempt (limit: 5 RPM, 20 RPD)

- One chat request for the same Nora question used the normal chat budget (160 output tokens). It took **107 s** and returned only `**Identify relevant details from notes:**` - no answer.
- Likely cause: Gemini 3 models spend output tokens on internal thinking, which counts against `maxOutputTokens`; a 160-token budget can be used up before visible text.
- A direct probe with `thinkingLevel: LOW` and 200 output tokens returned **HTTP 503** ("This model is currently experiencing high demand").
- **Fix and re-check (issue #58):** Google requests now get 512 extra output tokens of headroom, and non-lite `gemini-3*` models request `thinkingConfig.thinkingLevel = LOW` (lite models keep their minimal default). After the fix, `gemini-3.8-flash` still returned HTTP 503 after all retries (58 s). The same chat request to **gemini-3.5-flash** (also a non-lite Gemini 3 model) finished in **45 s** with a complete reply: "I initially leaned toward a mixed reaction to the harbor parking fee, but I shifted more toward expecting backlash as the discussion unfolded. Hearing from commuters like Tom and early-shift workers like Mara made it clear how heavily this fee impacts people who lack practical transit alternatives." So the new request shape is accepted by a non-lite Gemini 3 model and no longer cuts the reply off; a 3.8 Flash run is still open for when the model has capacity.

## 3. Local model backend with Ollama (`qwen2.5:0.5b`, 2 rounds)

Command: `manyglass run examples/harbor-fees.json --backend local --model qwen2.5:0.5b --seed 1 --rounds 2`.

- `GET /api/local` detection found Ollama with `qwen2.5:0.5b`; no API key was needed and no `Authorization` header was sent.
- Exit 0 in **13 s** for 2 rounds (20 turns).
- Action mix: 7 posts, 6 replies, 4 likes, 3 ignores (15.0%): 2 `no json`, 1 `missing target`. Every engaged turn changed a view (17 of 17 nonzero deltas, sum -78.2).
- Final mean view 42.2 (start 48.8); outcome "Mixed and divided". Agents moved with social pull: for example Diego 80 -> 64.2, Lena 75 -> 60.0, Ben 55 -> 61.4.
- **Quality limit:** the 0.5B model echoed seed sentences almost verbatim in many posts ("The environmental group supports the plan and will provide feedback after two weeks..."). It is fast and cheap, and the flow works end to end, but it is not good enough for quotes, chat, or the big-agent baseline. Use a larger local model or a cloud model with BYOK for those.

## 4. Desktop shell (`manyglass-desktop`)

- Release build: **3,758,592 bytes (3.58 MB)**, under the 20 MB budget; debug build 11.09 MB.
- `--smoke --data <temp>` exited 0 for both the debug and the release builds and printed:
  `{"page":"ok","api":"ok","local":"ok","webgpu":"adapter","title":"Manyglass","ua":"... Chrome/159.0.0.0 Safari/537.36 Edg/159.0.0.0"}`
- So in the native window: the embedded UI loaded, `/api/health` and `/api/local` answered on the ephemeral `127.0.0.1` port, and `navigator.gpu.requestAdapter()` returned an adapter in WebView2. `manyglass.db` was created in the data folder.
- Desktop CI passed on the PR: Windows (fmt, clippy, tests, release build, 20 MB budget, 6m26s) and Linux WebKitGTK check (2m9s).

### Web UI check (browser, Local model backend)

- Opened the Run tab on `http://127.0.0.1:8787` with Ollama running. Choosing **Local model** showed runtime "Ollama (1 model)" and model `qwen2.5:0.5b`; the picker came from `GET /api/local`.
- Clicked **Start run** with the example scenario (12 agents, rounds override 1): finished in **9.3 s**, the report rendered (run `r-6c7f777751b9`, model `qwen2.5:0.5b`, "Mixed and divided", mean view 42/100, timeline and group tables), and the **Ask an agent** box appeared with all agents.
- Asked one question in the chat box with the local backend: reply in **1.25 s** ("Mara I do not know or see the reactions of the crowd. My view is 55 out of 100, and I do not have enough information to provide an accurate prediction."), status cleared. Console logs had no errors; network calls were 200/202.
- Found and fixed a label bug: the runtime picker showed "1 models" for a single model (issue #61).

## 5. Release builds and draft GitHub Release

- **First run (51615381417, manual, before issue #63):** the CLI and desktop builds succeeded on Windows, Linux (WebKitGTK), and macOS and staged 4 files per OS, but all three jobs failed at `Upload artifacts`: "Failed to CreateArtifact: Artifact storage quota has been hit." That is an account-level Actions storage quota, not a build failure.
- **After the workflow change (issue #63 / PR #64):** manual run 51617404448 with `release_tag=v0.2.0-preview` succeeded on all three OS (Linux, macOS, Windows). It created a **draft** GitHub Release `v0.2.0-preview` (not published) with 12 assets, 4 per platform:
  - Windows x64: `manyglass.exe` 3,512,320 bytes; `manyglass-desktop.exe` 3,721,216 bytes
  - Linux x64: `manyglass` 3,916,816 bytes; `manyglass-desktop` 4,226,160 bytes
  - macOS: `manyglass` 3,040,064 bytes; `manyglass-desktop` 3,231,088 bytes
  - `LICENSE` and `README.md` for each platform.
- **Downloaded check (Windows assets from the draft):** the CLI printed the provider list (`openrouter`, `openai`, `anthropic`, ...); the desktop binary ran `--smoke --data <temp>` and printed `{"page":"ok","api":"ok","local":"ok","webgpu":"adapter","title":"Manyglass","ua":"... Chrome/159.0.0.0 Safari/537.36 Edg/159.0.0.0"}` with exit 0.
- The draft release was left unpublished for the owner (publish, or delete it, on the Releases page).
- Not checked: the `v*` tag publish path (no tag was pushed), and the Linux/macOS binaries were built but not run.

## Not verified

- **WebLLM inside the desktop window:** the webview reports WebGPU with an adapter, but loading and running a WebLLM model there was not tried. Until tested, use a local runtime (Ollama/LM Studio/llama.cpp) for local models in the desktop app.
- **macOS and Linux desktop runtime:** the release workflow built both binaries (macOS and Linux), but neither was run here; Linux gets a compile check in Desktop CI only. Local runs were Windows only.
- **Release tag publish path:** the draft-release path was verified by manual run; a `v*` tag push that publishes a release was not tried.
- **Installers / signing / auto-update:** the release workflow attaches plain binaries, not MSI/DMG/AppImage packages.
- **Gemini 3.8 Flash and other Gemini models:** 3.8 Flash never returned content (503). Besides 3.5 Flash-Lite (full run, chat, fork, score), only one 3.5 Flash chat call was checked. Other cloud providers (OpenAI, Anthropic, OpenRouter, ...) were not live-checked with fresh keys.
- **Scoring strength:** one seed per event on four small events. Do not read the crowd numbers as evidence of accuracy.
- **Local model quality:** only `qwen2.5:0.5b` was pulled and run; no larger local model (1B–8B) or grammar-constrained local decoding was tested.
