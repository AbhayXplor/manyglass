# 0004 — BYOK provider registry with presets

- **Status:** accepted
- **Date:** 2026-12-23

## Context

Users want to connect cloud models the way coding agents do. Pick a provider, paste an API key, pick a model. They should not need to type base URLs, find model names, or edit config files. This is also our path for the "single big agent" baseline in scoring tests.

## Decision

- Ship a **provider registry** with a preset for each supported provider:
  - OpenRouter, OpenAI, Anthropic, Google Gemini, Groq, DeepSeek, Mistral, Together, xAI (list may grow).
- Each preset defines the API style, base URL, auth header, and model-list method.
- The user flow is:
  1. Choose a provider.
  2. Paste the API key.
  3. The app verifies the key and fetches the model list.
  4. Choose a model from the list.
- No URL entry for preset providers. A "custom OpenAI-compatible" entry is an advanced option only.
- Keys are stored in a local file readable only by the user (never logged, never committed). The UI shows only the last four characters.
- API requests go from the local engine to the provider. Nothing goes through a Manyglass server.

## Consequences

- The registry needs a small adapter per API style (OpenAI-compatible, Anthropic Messages, Google Generative Language).
- Provider tests use recorded request shapes and run without real keys; a live check is manual.
- Model lists change over time, so the list is fetched live and cached briefly.
