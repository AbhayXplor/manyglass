# Open-Source Prediction & Simulation Engines — Research Report

**Prepared:** 23 December 2026
**Scope:** MiroFish and the projects around it: multi-agent simulation engines, LLM social simulation, LLM forecasting, and financial prediction agents.

**How to read the data:** Star, fork, language, and license figures come from the GitHub API and repository pages on 23 December 2026. These numbers change daily. "License" is what GitHub reports; when a README states a license that GitHub does not list, this report says so. Many projects here were created in 2026 and are small or experimental. A high star count shows interest, not accuracy.

---

## 0. TL;DR

- **MiroFish is the largest project in this niche** (≈87.4k stars, 13.2k forks, AGPL-3.0). Its recipe: take seed documents, build a knowledge graph, create AI agent personas, run them on two simulated social networks (X/Twitter-like and Reddit-like) for many rounds, then write a report and let you chat with the agents.
- **A whole family grew around it.** There are 20+ forks and derivatives. Most fix two pain points: the Zep Cloud dependency and the Chinese-only UI. A few add real domain logic (3GPP standards meetings, tennis, BTC liquidation risk).
- **The closest independent rival is MiroShark** (≈1.5k stars, AGPL-3.0). It targets lower cost and faster runs ($1, 100+ grounded agents, under 10 minutes, per its README). It adds a prediction market as a third platform, counterfactual branching, and per-agent tools.
- **The academic side is deeper but less product-like:** OASIS (the engine inside MiroFish), AgentSociety, Concordia (DeepMind), YuLan-OneSim, GenSim, SocioVerse, AgentTorch. They focus on scale and social-science experiments, not on "upload a file, get a forecast."
- **A separate track measures forecasting quality:** ForecastBench, FutureX, Forecast-Dojo, Prophet Arena, PrediBench, PolyBench, Metaculus tools. **Almost none of the simulation engines connect to these benchmarks.** That is the clearest gap in the niche.
- **Evidence is thin.** No major engine publishes a backtest of its forecasts. The one derivative that did (StandardSim) found the simulated discussion added no predictive information beyond a simple base rate. Several projects now label their output as "exploratory" or "hypotheses, not predictions."
- **Licensing matters.** The MiroFish family is AGPL-3.0 (network copyleft). Academic frameworks are mostly Apache-2.0 or MIT. Finance projects are mostly MIT/Apache-2.0.

---

## 1. MiroFish — the baseline

| Item | Value |
|---|---|
| Repo | [666ghj/MiroFish](https://github.com/666ghj/MiroFish) |
| Stars / forks | ≈87,402 / 13,240 |
| License | AGPL-3.0 |
| Main language | Python (backend) + web frontend |
| Created / last push | 26 Nov 2025 / 16 Oct 2026 |
| Authors / backing | 666ghj (BaiFu); incubated by Shanda Group |
| Site | [mirofish.ai](https://mirofish.ai); live demo on GitHub Pages |

**Pipeline (5 steps):**
1. **Graph building** — extract entities and relations from seed documents into a GraphRAG knowledge graph in Zep Cloud.
2. **Environment setup** — turn entities into agents with generated personas and a simulation config.
3. **Simulation** — run agents on two simulated platforms (Twitter-like, Reddit-like) via **OASIS**, round by round; write new memories back to the graph.
4. **Report generation** — a ReportAgent with tools reads the simulated world and writes a prediction report.
5. **Deep interaction** — chat with any simulated agent or with the ReportAgent.

**Stack and requirements:** Python 3.11–3.12 with `uv`; Node 18+; backend Flask API on port 5001 and frontend on port 3000; Docker Compose option. Needs an OpenAI-compatible LLM endpoint (default: Qwen-plus on Alibaba Bailian) and a Zep Cloud key. The README warns that LLM use is heavy and suggests fewer than 40 rounds at first.

**Known weaknesses (from outside reviews and the repo's own FAQ):**
- Depends on Zep Cloud (free tier is limited).
- No published backtest. Critics call the output a "rehearsal, not a forecast."
- Chinese-first UI and docs.
- Cost grows quickly with agents and rounds.

---

## 2. Group A — Forks and derivatives of MiroFish

These share the MiroFish pipeline. They differ in what they replaced (graph backend, UI, engine) or what domain they target.

| Project | Stars | License | Created | What it changes |
|---|---|---|---|---|
| [nikmcfly/MiroFish-Offline](https://github.com/nikmcfly/MiroFish-Offline) | ≈2.8k | AGPL-3.0 | Mar 2026 | Fully local: Neo4j CE 5.15 replaces Zep Cloud; Ollama (qwen2.5, nomic-embed-text) replaces cloud LLM; English UI (1,000+ strings). Abstract `GraphStorage` interface, hybrid search (0.7 vector + 0.3 BM25). Needs 16–32 GB RAM and 10–24 GB VRAM. |
| [SCTY-Inc/mirofish-cli](https://github.com/SCTY-Inc/mirofish-cli) (was amadad/mirofish-cli) | ≈334 | AGPL-3.0 | Mar 2026 | English, CLI-only fork. Built for agent workflows: outputs a machine-readable `verdict.json` next to the report. Supports Claude/Codex CLI. |
| [go-mirofish/go-mirofish](https://github.com/go-mirofish/go-mirofish) | ≈17 | AGPL-3.0 | Apr 2026 | Go gateway replaces the Python/Flask control plane. Local-first, fewer moving parts. |
| [OneZe1023/MiroFish-Neo4j](https://github.com/OneZe1023/MiroFish-Neo4j) | ≈1 | AGPL-3.0 | Jun 2026 | Local Neo4j backend for graph storage and search; keeps the original workflow. |
| [justinfinnn/MiroFish](https://github.com/justinfinnn/MiroFish) | ≈2 | AGPL-3.0 | Mar 2026 | Local Neo4j + Graphiti graph backend; optional "Codex OAuth" mode for use without an LLM API key. |
| [zanima/mirofish-english](https://github.com/zanima/mirofish-english) | ≈0 | AGPL-3.0 | Mar 2026 | English-maintained derivative; Ollama and multiple cloud providers; local or Docker. |
| [Polypod/StandardSim](https://github.com/Polypod/StandardSim) | ≈1 | AGPL-3.0 | Mar 2026 | The most substantial fork. Replaced the OASIS social-media engine with a **3GPP standards-meeting engine**: reads meeting contributions (Tdocs), maps issues and options, lets one delegate per company argue, applies a chair rule, and ranks how likely each proposal is to be agreed. Graph is Graphiti on Neo4j. |
| [Addition-works/RealityFish](https://github.com/Addition-works/RealityFish) | ≈1 | AGPL-3.0 | Apr 2026 | Grounds the simulation in real social-media entities before predicting reactions to a future event. |
| [ASGCompute/NemoFish](https://github.com/ASGCompute/NemoFish) | ≈3 | GPL-3.0 | Mar 2026 | Sports vertical: 6 agents analyze 971k+ tennis matches across 57 years to forecast outcomes and find market inefficiencies. |
| [breloom22/mirofish-smartmoney](https://github.com/breloom22/mirofish-smartmoney) | ≈0 | AGPL-3.0 | Apr 2026 | Crypto vertical: simulates institutional behavior in BTC/ETH futures to detect cascade-liquidation risk. |
| [y3519712124-ui/MiroFish-skills](https://github.com/y3519712124-ui/MiroFish-skills) | ≈1 | MIT | Jun 2026 | Portable "MiroFish-style" skill for Codex, Claude Code, OpenClaw, Hermes. No backend needed. |
| [khuranaviki/swarm_pred_miro_fish](https://github.com/khuranaviki/swarm_pred_miro_fish) | ≈0 | none listed | Mar 2026 | Not a UI fork: a LightGBM ensemble with MiroFish-inspired debate, graph memory, and error interrogation. |

**What the forks tell us**
1. **Zep Cloud is the #1 friction.** At least five forks replace it with local Neo4j/Graphiti.
2. **Language and setup are #2.** English UI, CLI-only, and one-command installs are common changes.
3. **Domain specialization is the #3 theme.** Standards meetings, sports, crypto, and agent-workflow outputs are the directions people push it.
4. **StandardSim is the only one with a published backtest** (see section 7).

---

## 3. Group B — Independent projects in the same genre

These are not MiroFish forks. They build the same kind of product: input a scenario, run a swarm of LLM agents, get a report.

### 3.1 MiroShark — the closest rival
- Repo: [aeonfun/MiroShark](https://github.com/aeonfun/MiroShark) (the `MiroShark/MiroShark` link redirects here). ≈1,508 stars, 309 forks, AGPL-3.0, Python + Node, created Mar 2026, still active (last push Dec 2026).
- Pitch: **"Simulate anything, for $1 and less than 10 minutes, with 100+ grounded agents."** These are the project's own claims.
- Pipeline: input → build world → swarm → report.
- **Platforms:** X (Twitter), Reddit, and a **prediction market**. Agents post, argue, and trade.
- **Grounding:** five layers of real context per agent (demographic seed, web enrichment, semantic search, relationships, graph attributes).
- **Features:** Smart Setup (doc → Bull/Bear/Neutral scenarios), "Just Ask" (question with no document, researched into a seed briefing), **counterfactual branching** (fork a running simulation and inject an event), **Director Mode** (inject breaking news mid-run), per-agent MCP tools (real web search/APIs), article generation, a public gallery, and verified predictions.
- **Stack and access:** one OpenRouter key, Neo4j graph, local runner script; also Docker/Ollama/cloud deploy files. Docs for HTTP API, CLI, MCP, webhooks. Publishes a Hugging Face dataset (`MiroShark/social-prediction-market-sim`).
- **Notes:** the project has a crypto token ($miroshark). Treat marketing claims ($1, 10 min, "verified predictions") as unverified until tested.
- **Vs. MiroFish:** MiroFish is bigger and more established; MiroShark aims at cheaper, faster, more grounded runs and adds markets and live intervention.

### 3.2 Others

| Project | Stars | License | Stack | What it is |
|---|---|---|---|---|
| [666ghj/BettaFish](https://github.com/666ghj/BettaFish) | ≈42.9k | GPL-2.0 (README) | Python, Flask, PostgreSQL | Same author as MiroFish. A **public-opinion analysis** system: crawls 30+ social platforms, then 4 agents (Query, Media, Insight, Report) research in parallel and debate through a "Forum Engine" with an LLM host, then write a report. MiroFish is its "prediction" successor. Disclaimer: study/academic use only. |
| [DeepCogLab/posim](https://github.com/DeepCogLab/posim) | ≈44 | MIT (README) | Python, PyTorch, OpenAI-compatible LLM | **POSIM**: a research framework for social-media opinion evolution and governance. Agents use a **Social-BDI** cognitive model (Perception → Belief → Desire → Intention → Action) with emotion and bias. A **Hawkes process** time engine (self-exciting event activity + daily rhythm) at 10-minute resolution. Four agent types (users, opinion leaders, media, government). Supports counterfactual interventions (event injection, node control, cognitive editing). Validated on Weibo crisis data. No web UI; config + scripts. |
| [TheQmaks/crowdcast](https://github.com/TheQmaks/crowdcast) | ≈14 | MIT | Claude Code skill (Markdown + JSON) | Zero-infrastructure version: runs inside Claude Code as `/crowdcast simulate`. Two modes: **forecast** (stakeholder/social simulation, 50+ agents, 50–100 rounds) and **creative** (characters, narrative arcs). File-based state, resumable, agent interviews in the terminal. Practical limit ≈100 agents. Cost is included in a Claude subscription. |
| [anzalarizqi/guppyfish](https://github.com/anzalarizqi/guppyfish) | ≈0 | MIT | TypeScript (Node/Python), React frontend | Local-first, bring-your-own-key ABM. You set a **population profile** (location, 10–100 agents, age, gender, education, occupation, religiosity, urban/rural). Agents take stances (pro/neutral/contra) over rounds; authority shifts by who gets cited. Report: stance distribution, trends, clusters, influencers, risk flags. Says openly: "behavioral hypotheses, not statistical predictions." |
| [tapriliando/viralix](https://github.com/tapriliando/viralix) | ≈2 | Apache-2.0 | FastAPI, React, Supabase pgvector, optional Zep/Apify/Redis | **VIRALIX**: predicts society-level response to launches, campaigns, crises, and narratives. Role swarms (public, creator, influencer, brand, academic, media). Per-agent sentiment, GraphRAG, virality score, platform ranking, PDF export. Early project; its roadmap lists a backtesting loop. |
| [sii-research/SocioVerse2](https://github.com/sii-research/SocioVerse2) | ≈30 | Apache-2.0 | Python | Longitudinal social-simulation framework with a human-AI co-evolution idea. Successor to SocioVerse (see section 4). |

---

## 4. Group C — Academic and general social-simulation frameworks

These are reusable libraries or research platforms for building simulations. They are closer to infrastructure than to a finished prediction product.

| Project | Stars | License | Scale claim | Key idea |
|---|---|---|---|---|
| [camel-ai/oasis](https://github.com/camel-ai/oasis) | ≈5.6k | Apache-2.0 | up to 1M agents | The engine inside MiroFish. X/Twitter- and Reddit-like platforms, 23 actions, recommender system, time engine, scalable inference. Studies information spread, polarization, herd behavior. Actively maintained. |
| [tsinghua-fib-lab/AgentSociety](https://github.com/tsinghua-fib-lab/AgentSociety) | ≈1.5k | Apache-2.0 | 10k+ agents, ~5M interactions (v1) | Social-science platform with urban, social, and economic environments. Experiments: polarization, inflammatory messages, UBI, hurricane shocks. "AgentSociety 2" is an LLM-native research environment where AI social scientists and simulated participants work together, on a Ray runtime. |
| [google-deepmind/concordia](https://github.com/google-deepmind/concordia) | ≈2.0k | Apache-2.0 | general library | Tabletop-RPG pattern: agents describe actions in natural language; a **Game Master** entity adjudicates the environment. Flexible and grounded, but you build the scenario and measures. |
| [RUC-GSAI/YuLan-OneSim](https://github.com/RUC-GSAI/YuLan-OneSim) | ≈254 | Apache-2.0 | up to 100k agents, 50+ scenarios | Build a scenario in natural language → executable simulation. "AI social researcher" workflow from topic to report. NeurIPS 2025 workshop. |
| [TangJiakai/GenSim](https://github.com/TangJiakai/GenSim) | ≈89 | MIT (README) | up to 100k agents | General programming framework for custom social simulations, distributed execution, error-correction for long runs. NAACL 2025 demo. Small repo (few commits). |
| [FudanDISC/SocioVerse](https://github.com/FudanDISC/SocioVerse) | ≈225 | Apache-2.0 | 10M-user profile pool | World model for social simulation: environment, user engine, scenario orchestration, behavior generation. Tasks include **US election prediction**, breaking-news feedback, and a national economic survey. The repo mainly has questionnaires, metrics, and eval code; the core world model was listed as "coming soon." |
| [AgentTorch/AgentTorch](https://github.com/AgentTorch/AgentTorch) | ≈667 | AGPL-3.0 | millions of agents | Large Population Models: GPU tensorized, differentiable ABM. Can compose with LLMs and neural nets. Case study: 8.4M-agent New York model (disease waves, unemployment). Strong for quantitative, calibrated domains; needs real data and a domain model. |
| [mesa/mesa](https://github.com/mesa/mesa) | ≈4.0k | Apache-2.0 | classic ABM | The standard Python agent-based modeling library (since 2014). No LLM built in; useful as the simulation substrate under rule-based agents. |
| [joonspk-research/generative_agents](https://github.com/joonspk-research/generative_agents) | ≈22.5k | Apache-2.0 | 25 agents | The original Stanford "Smallville" paper code: memory, reflection, planning. Seminal but a small research prototype; not maintained as a platform. |
| [OpenBMB/AgentVerse](https://github.com/OpenBMB/AgentVerse) | ≈5.2k | Apache-2.0 | framework | Multi-agent framework with task-solving and simulation parts. The maintainers say the simulation code is being refactored; stable code is on an old branch. |
| [HumanoidAgents/HumanoidAgents](https://github.com/HumanoidAgents/HumanoidAgents) | ≈332 | Apache-2.0 | small | Adds "System 1" states to agents: basic needs, emotions, relationship closeness. Useful design reference for believable behavior. |
| [sotopia-lab/sotopia](https://github.com/sotopia-lab/sotopia) | ≈354 | MIT | 2-agent role-play (up to 150 in SOTOPIA-S4) | Evaluates social intelligence of agents in goal-driven conversations. Not a population simulator. |
| [altera-al/project-sid](https://github.com/altera-al/project-sid) | ≈1.4k | none | 10–1000+ agents | Research report (paper) only; no simulation code in the repo. Agents in Minecraft developing roles and rules. |
| [agentscope-ai/agentscope](https://github.com/agentscope-ai/agentscope) | ≈37.9k | Apache-2.0 | general framework | Not a social simulator. A general production agent framework; a possible base for building orchestration. |

**Curated list:** [Wanying-He/awesome-llm-social-simulation](https://github.com/Wanying-He/awesome-llm-social-simulation) tracks platforms, papers, and benchmarks in this area. It also lists projects not covered here (e.g., AIvilization, GMASS, ProSim).

---

## 5. Group D — Forecasting benchmarks and forecasting agents

This is the "does it actually predict well?" side of the niche. These projects score forecasts of real events, mostly with proper scoring rules (Brier score) or prediction-market profit.

| Project | Stars | License | What it is |
|---|---|---|---|
| [forecastingresearch/forecastbench](https://github.com/forecastingresearch/forecastbench) | ≈101 | MIT | Dynamic, contamination-free benchmark of LLM forecasting vs. public and expert human forecasters. Continuously adds new unresolved questions (from markets and time series), scores forecasts, runs leaderboards and a tournament. ICLR 2025. |
| [Futurex-ai/Futurex-Eval](https://github.com/Futurex-ai/Futurex-Eval) | ≈0 | none listed | Scoring/eval code for **FutureX** (paper arXiv 2508.11987, ICLR 2026): a live benchmark for agents predicting real future events, with multiple-choice, numeric, string, and ranking answers. Live data on Hugging Face (`futurex-ai/Futurex-Online`). |
| [Forecast-Dojo/Forecast-Dojo](https://github.com/Forecast-Dojo/Forecast-Dojo) | ≈6 | MIT (core) | Replays 1,568 resolved Polymarket events as dated forecast steps (6,122 steps). At each step the agent can only read news published up to that day, run Python, and keep an optional "belief notebook." Scored against hidden outcomes. Good for **leak-free backtesting** and collecting training traces. Finding: every tested model trails the market (best Brier 0.546 vs market 0.498). |
| [Prophet Arena](https://prophetarena.co/) + [ai-prophet/ai-prophet](https://github.com/ai-prophet/ai-prophet) | ≈4 | MIT | Live AI forecasting benchmark and leaderboard. SDK/CLI client for submitting agents. Some datasets are research-only. No public backend repo found. |
| [PresageLabs/PrediBench](https://github.com/PresageLabs/PrediBench) | ≈24 | MIT (README) | Live benchmark: models bet $1 daily on top Polymarket events; tracks profit and other metrics. Tests research + probability + decision in one loop. |
| [NostalgiaJohn/PolyBench](https://github.com/NostalgiaJohn/PolyBench) (was PolyBench/PolyBench) | ≈22 | none listed | Benchmark of LLMs as trading agents on live prediction markets: resolution rules + order-book snapshots + time-aligned news. 38,666 markets. Metrics: Confidence-Weighted Return, APY, Sharpe. |
| [Metaculus/forecasting-tools](https://github.com/Metaculus/forecasting-tools) | ≈94 | MIT | Bot framework and toolkit for Metaculus tournaments: question API, LLM integration, research helpers, cost tracking, example bots. One of the most directly reusable scaffolds for a forecasting bot. |
| [TimeCopilot/timecopilot](https://github.com/TimeCopilot/timecopilot) | ≈649 | MIT | Agentic **time-series** forecasting framework built on LLMs + time-series foundation models (forecast, cross-validate, detect anomalies). For numeric series, not event forecasting. |

**Key observation:** these benchmarks are open and usable, but the simulation engines in groups A–C do not report scores on them. Simulation outputs are usually prose reports, which are hard to score without a conversion step (e.g., "will X happen by date Y?" → probability).

---

## 6. Group E — Finance and market prediction agents

Same multi-agent pattern, applied to markets. Two sub-types: **research/trading assistants** and **market simulators**.

### Research and trading assistants

| Project | Stars | License | What it does |
|---|---|---|---|
| [TauricResearch/TradingAgents](https://github.com/TauricResearch/TradingAgents) | ≈127k | Apache-2.0 | The most-starred project in this whole report. A simulated trading firm: fundamental, sentiment, and technical analysts → bull/bear researchers debate → trader → risk team → fund manager. Note: GitHub now lists TypeScript as the main language (the original paper code was Python). |
| [AI4Finance-Foundation/FinRobot](https://github.com/AI4Finance-Foundation/FinRobot) | ≈8.6k | Apache-2.0 | Agent platform for finance: equity research, quant trading, risk, investment banking. "Models reason, software computes, agents orchestrate, systems verify." |
| [AI4Finance-Foundation/FinGPT](https://github.com/AI4Finance-Foundation/FinGPT) | ≈21.8k | MIT | Open financial LLM toolkit: data pipelines, LoRA fine-tuning, sentiment and forecasting tasks. A component, not an agent system. |
| [shiyu-coder/Kronos](https://github.com/shiyu-coder/Kronos) | ≈50.6k | MIT | Foundation model for financial K-line (OHLCV) series. Pretrained on 12B+ records from 45 exchanges. The strongest option here for pure numeric price/volatility forecasting. |
| [pipiku915/FinMem-LLM-StockTrading](https://github.com/pipiku915/FinMem-LLM-StockTrading) | ≈978 | MIT | Single-agent trading LLM with layered memory (different time scales) and a character design. Good memory-design reference. |
| [The-FinAI/FinCon](https://github.com/The-FinAI/FinCon) | ≈76 | MIT | Manager–analyst hierarchy with verbal reinforcement from risk feedback. Mostly descriptive repo; runnable-code status unclear. |
| [DVampire/FinAgent](https://github.com/DVampire/FinAgent) | ≈78 | MIT | Multimodal trading agent (numbers, text, chart images) with reflection. Small repo. |
| MarketSenseAI | — | not verified | Research papers on GPT-based equity analysis and a 2.0 chain of specialist agents with RAG. No verified public code repo. |

### Market simulators (agents trading in a simulated market)

| Project | Stars | License | What it does |
|---|---|---|---|
| [MingyuJ666/Stockagent](https://github.com/MingyuJ666/Stockagent) | ≈726 | none listed | Multi-agent simulated stock market to study how external events move investor behavior and prices. |
| [FreedomIntelligence/TwinMarket](https://github.com/FreedomIntelligence/TwinMarket) | ≈234 | MIT | LLM investor agents with a Belief-Desire-Intention structure, social network/forum, news, and a matching engine. Studies bubbles and collective behavior. NeurIPS 2025. |
| [SimulacraBusiness/econsimulacra](https://github.com/SimulacraBusiness/econsimulacra) | ≈11 | MIT | Macro-economic sim: household consumption, firm pricing, narrative diffusion, mobility. |

**Key observation:** the financial track is mature and has the most stars. It also has clearer ground truth (prices) than social/opinion forecasting, so backtesting is easier. None of these share code with MiroFish's social-media approach.

---

## 7. Evidence check — how real are the predictions?

This is the weakest part of the niche. What the sources actually show:

- **MiroFish:** No published backtest of its predictions against real outcomes. Its own site calls results "exploratory outputs" that need review before decisions. The repo FAQ describes it as a composition of OASIS (agent environment), LLMs (ontology, personas, behavior, reports), Zep (graph + memory), and ReportAgent (analysis). One reviewer summarized it as "a rehearsal, not a forecast." Independent tests (e.g., an intnews.it review and a WPP Research blog) tested the swarm on open-ended questions and questioned the cost/benefit.
- **StandardSim (MiroFish fork):** the one derivative with a measured backtest. Against real chair notes from 3GPP RAN2 meetings (#133bis–#136, 6G user plane, 21 agenda items):
  - The proposal likelihood rank put agreed options above others, **AUC ≈ 0.64**.
  - **Calibration was no better than the base rate.**
  - **The simulated discussion added no predictive information** beyond the base rate; it was useful for explanation (who argued what, who moved, compromises).
  - Cost reference on one DGX Spark with a 35B model: roughly 18 hours per meeting without "thinking," ~30 hours with thinking.
- **GuppyFish:** states directly that it generates "behavioral hypotheses, not statistical predictions" and is not a replacement for surveys or fieldwork.
- **Forecast-Dojo:** on 1,568 real resolved events, **every tested model trailed the market** (best Brier 0.546 vs market 0.498). This sets a realistic bar: beating prediction-market prices is hard.
- **Benchmarks exist but are unused by the simulators:** ForecastBench, FutureX, Forecast-Dojo, Prophet Arena, and PolyBench can score forecasts of real events. None of the MiroFish-style engines report scores on them.
- **Academic frameworks** (AgentSociety, OASIS, SocioVerse, AgentTorch) publish papers with experiments, but their claims are about reproducing social phenomena and exploring interventions, not about calibrated forecasts of specific future events.

**Bottom line:** the niche sells *scenario rehearsal and structured reasoning*, not validated prediction. A project that adds honest measurement (dated backtests, Brier scores, calibration, clear baselines) would stand out.

---

## 8. Cross-cutting patterns (what every project shares)

**1. The pipeline is the same everywhere.**
`seed input → ontology/entity extraction → knowledge graph → persona generation → multi-round agent simulation → report → chat with agents`.
Some projects call steps differently, but the shape is constant. MiroShark splits it into 5 phases; Viralix does it in 5 stages; Crowdcast runs 4 subagent phases.

**2. Memory and graph backends vary little in kind:**
- Zep Cloud (MiroFish, Viralix optional) — paid, has a free tier.
- Neo4j + Graphiti or custom extraction (MiroFish-Offline, StandardSim, justinfinnn, MiroShark) — local.
- Supabase pgvector (Viralix).
- Plain JSON files (Crowdcast, GuppyFish) — simplest.

**3. Simulation substrate options:**
- OASIS: X/Twitter-like + Reddit-like platforms (MiroFish, Viralix, forks).
- A prediction market or order book (MiroShark, StockAgent, TwinMarket).
- A custom rules-based meeting engine (StandardSim).
- A custom social-network/Hawkes process model (POSIM).
- A simple structured round loop (GuppyFish, Crowdcast, POSIM-lite).

**4. LLM providers:** almost all accept any OpenAI-compatible API. Common choices: OpenRouter (MiroShark), Qwen/DashScope (MiroFish default), Ollama local models (MiroFish-Offline, POSIM), Claude subscription (Crowdcast), GLM (GuppyFish).

**5. Access surfaces:** web UI (Vue/React), CLI-only (mirofish-cli), Claude Code skill (Crowdcast, MiroFish-skills), MCP tools and webhooks (MiroShark), JSON verdict output for agent pipelines (mirofish-cli).

**6. Cost and speed (project-stated, not verified):**
- MiroFish: high LLM use; README suggests <40 rounds first.
- MiroShark: "$1 and under 10 minutes" per simulation.
- Crowdcast comparison: MiroFish needs Zep Cloud (~$25/mo) plus $5–15/run in LLM cost; Crowdcast runs inside the Claude subscription; Zep free tier allows ~1 simulation/month (per Crowdcast's README).
- GuppyFish: 100 agents × 20 rounds took 179 minutes off-peak and 252 minutes at peak on a paid API; local Ollama avoids rate limits.
- StandardSim: ~18–30 hours per full 3GPP meeting on local hardware.

**7. Licenses:**
- MiroFish family and AgentTorch: **AGPL-3.0** (if you modify it and offer it as a network service, you must publish source).
- Academic frameworks: mostly **Apache-2.0** or MIT.
- Finance: mostly MIT/Apache-2.0; a few have no license (StockAgent, StockAgent-like repos) — do not reuse without permission.

**8. Maturity split:** the big-star projects are either academic (Generative Agents, TradingAgents) or the MiroFish family. Most 2026 spin-offs have <50 stars and little maintenance.

---

## 9. Gaps and opportunities in the niche

1. **Evaluation and calibration.** No simulation engine reports Brier scores or backtests. Adding a replay backtest (like Forecast-Dojo) and calibration reporting to a MiroFish-style engine would be a clear differentiator. StandardSim shows the mechanism: convert simulation output into ranked, scoreable claims and compare with real outcomes.
2. **Local-first, cheap, fast.** The most successful fork (MiroFish-Offline, ≈2.8k stars) and MiroShark both target this. Zep Cloud removal by itself attracts users.
3. **Grounding in real people and data.** Forks and rivals (MiroShark, RealityFish, SocioVerse) try to anchor personas in real profiles, demographics, or live web data instead of LLM imagination alone.
4. **Hybrid models.** POSIM (Hawkes process + BDI) and AgentTorch (differentiable ABM + LLMs) mix mechanistic models with LLMs, which is more defensible for quantitative claims than pure LLM role-play.
5. **Vertical applications.** Forks went to 3GPP standards meetings, tennis, crypto liquidation risk. Other obvious verticals: PR/crisis, policy, product launch, elections, supply chain. A vertical gives you ground truth to backtest against.
6. **Agent-native interfaces.** CLI with `verdict.json` (mirofish-cli), Claude Code skills (Crowdcast, MiroFish-skills), MCP tools and webhooks (MiroShark). Users want to plug the engine into existing agent workflows.
7. **Different simulation substrates.** Most engines only do social media posts. Markets (MiroShark), meetings (StandardSim), and economic agents (EconSimulacra) are less crowded.
8. **Trust features.** Citations of real posts/trades in reports (MiroShark), PDF export, traceable decision chains (POSIM), intervention/counterfactual tools. Buyers care about *why*, not only the score.

---

## 10. How to choose a base (decision guide)

| If the goal is... | Best starting point | Why |
|---|---|---|
| Fastest path to a working MiroFish-like product | **MiroFish** (original) | Most complete, big community, active, documented. Accept Zep Cloud + Chinese-first docs. |
| Same, but fully local / offline / English | **nikmcfly/MiroFish-Offline** or **MiroShark** | Offline fork has 2.8k stars and Neo4j + Ollama; MiroShark is more modern (prediction market, MCP, branching, CLI/API). |
| Low cost, no infrastructure, agent-skill style | **Crowdcast** or **MiroFish-skills** | Runs in Claude Code; Markdown/JSON only. Limit ~100 agents. |
| Cheapest engine with prediction-market angle | **MiroShark** | $1/run claim, three platforms, grounded agents. Check the token and marketing claims first. |
| Research-grade social simulation at scale | **OASIS** + **AgentSociety** / **Concordia** / **YuLan-OneSim** | Peer-reviewed, Apache-2.0, large-scale runtimes. You build the forecasting layer. |
| Quantitative, calibrated forecasting with real data | **AgentTorch** or **POSIM** | Hybrid mechanistic + LLM models; measurable. |
| Quantitative finance / trading | **TradingAgents**, **FinRobot**, **Kronos** | Mature, popular, MIT/Apache. |
| Honest measurement layer | **Forecast-Dojo**, **ForecastBench**, **FutureX** | Replay backtests, proper scoring rules, human/market baselines. |
| A clean, small engine you fully control | Build from OASIS or a simple round loop | Avoids AGPL forks and cloud dependencies; cheaper to reason about. |

**License warning:** forking MiroFish (or any AGPL project) means your modified network service must publish its source. If that is a problem, start from Apache/MIT components (OASIS, Concordia, AgentSociety) or build your own loop.

---

## 11. Sources

**Main repos**
- MiroFish: https://github.com/666ghj/MiroFish
- BettaFish: https://github.com/666ghj/BettaFish
- MiroShark: https://github.com/aeonfun/MiroShark
- MiroFish-Offline: https://github.com/nikmcfly/MiroFish-Offline
- mirofish-cli: https://github.com/SCTY-Inc/mirofish-cli
- go-mirofish: https://github.com/go-mirofish/go-mirofish
- StandardSim: https://github.com/Polypod/StandardSim
- POSIM: https://github.com/DeepCogLab/posim
- Viralix: https://github.com/tapriliando/viralix
- Crowdcast: https://github.com/TheQmaks/crowdcast
- GuppyFish: https://github.com/anzalarizqi/guppyfish
- RealityFish: https://github.com/Addition-works/RealityFish
- NemoFish: https://github.com/ASGCompute/NemoFish

**Academic frameworks**
- OASIS: https://github.com/camel-ai/oasis (paper arXiv 2411.11581)
- AgentSociety: https://github.com/tsinghua-fib-lab/AgentSociety (paper arXiv 2502.08691)
- Concordia: https://github.com/google-deepmind/concordia (paper arXiv 2312.03664)
- YuLan-OneSim: https://github.com/RUC-GSAI/YuLan-OneSim (paper arXiv 2505.07581)
- GenSim: https://github.com/TangJiakai/GenSim (NAACL 2025 demo)
- SocioVerse: https://github.com/FudanDISC/SocioVerse (paper arXiv 2504.10157)
- SocioVerse2: https://github.com/sii-research/SocioVerse2
- AgentTorch: https://github.com/AgentTorch/AgentTorch (AAMAS 2025 paper arXiv 2409.10568)
- Mesa: https://github.com/mesa/mesa
- Generative Agents: https://github.com/joonspk-research/generative_agents (UIST 2023)
- Sotopia: https://github.com/sotopia-lab/sotopia (ICLR 2024)
- AgentVerse: https://github.com/OpenBMB/AgentVerse
- Humanoid Agents: https://github.com/HumanoidAgents/HumanoidAgents
- Project Sid: https://github.com/altera-al/project-sid
- Curated list: https://github.com/Wanying-He/awesome-llm-social-simulation

**Forecasting benchmarks and tools**
- ForecastBench: https://github.com/forecastingresearch/forecastbench
- FutureX: https://github.com/Futurex-ai/Futurex-Eval (paper arXiv 2508.11987)
- Forecast-Dojo: https://github.com/Forecast-Dojo/Forecast-Dojo
- Prophet Arena: https://prophetarena.co/ and https://github.com/ai-prophet/ai-prophet
- PrediBench: https://github.com/PresageLabs/PrediBench
- PolyBench: https://github.com/NostalgiaJohn/PolyBench
- Metaculus forecasting tools: https://github.com/Metaculus/forecasting-tools
- TimeCopilot: https://github.com/TimeCopilot/timecopilot

**Finance**
- TradingAgents: https://github.com/TauricResearch/TradingAgents
- FinRobot: https://github.com/AI4Finance-Foundation/FinRobot
- FinGPT: https://github.com/AI4Finance-Foundation/FinGPT
- Kronos: https://github.com/shiyu-coder/Kronos
- FinMem: https://github.com/pipiku915/FinMem-LLM-StockTrading
- FinCon: https://github.com/The-FinAI/FinCon
- FinAgent: https://github.com/DVampire/FinAgent
- StockAgent: https://github.com/MingyuJ666/Stockagent
- TwinMarket: https://github.com/FreedomIntelligence/TwinMarket
- EconSimulacra: https://github.com/SimulacraBusiness/econsimulacra

**Reviews and critiques**
- MiroFish FAQ (issue #726): https://github.com/666ghj/MiroFish/issues/726
- "What is MiroFish?" (mirofish.co.uk guide): https://mirofish.co.uk/guides/what-is-mirofish
- "MiroFish Explained: Swarm AI Forecasting, Tested" (intnews.it)
- WPP Research on MiroFish and swarm intelligence: https://research.wpp.com/blog/mirofish-is-swarm-intelligence-worth-the-cloud-bill

---

## 12. Open questions for our discussion

1. Which domain do you want to predict? (social opinion, policy, markets, a specific industry, fiction, or general purpose?)
2. Is the goal a product, research, or a personal tool?
3. Local/offline or cloud? What is the budget per run?
4. Is evaluation/backtesting a core feature, or only the simulation?
5. Would AGPL-3.0 license terms be acceptable for a fork?
6. Do you want a web UI, a CLI/agent skill, or an API?

*Note: Some repos were renamed during research. `MiroShark/MiroShark` now resolves to `aeonfun/MiroShark`; `amadad/mirofish-cli` resolves to `SCTY-Inc/mirofish-cli`; `PolyBench/PolyBench` resolves to `NostalgiaJohn/PolyBench`.*

