# 0003 — Small models for the crowd, bigger models for the few

- **Status:** accepted
- **Date:** 2026-12-23

## Context

The crowd needs many calls: every agent, every round. Large cloud models make this slow and costly. Small models (0.5–1B) run locally. In the browser they need WebGPU. Research shows small models are weak at open-ended reasoning but usable for narrow tasks, especially after fine-tuning. Fine-tuning does not close the full gap to big models.

## Decision

- **Crowd agents** use one small model shared by all agents: about 0.5–1B parameters, run in the browser over WebGPU (WebLLM). The first supported models are selected from the WebLLM catalog (e.g. Qwen3-0.6B, Llama-3.2-1B).
- Each crowd call is a narrow task: read a few posts, choose one action, write one or two short sentences, and give a small stance change.
- **Key agents, seed research, and the final report** may use a larger local model (2–4B) or a cloud model through BYOK.
- **Runtimes, in order:**
  1. Browser on WebGPU. No install.
  2. BYOK cloud providers for big models.
  3. Optional local OpenAI-compatible endpoint (e.g. a local model server).
  4. Later: a tiny Rust helper for weak GPUs or faster local runs.
- The engine talks to models through one `Model` trait. Any backend can fill any role.

## Consequences

- Crowd prompts must stay small. The engine sends short persona summaries and a few feed items, never full histories.
- WebGPU support differs by browser. A fallback message and the cloud/local options cover weak devices.
- Fine-tuned crowd models are a later experiment. They are tested against the base models before becoming defaults.
