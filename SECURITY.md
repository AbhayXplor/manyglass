# Security Policy

## Supported versions

Manyglass is pre-alpha. Only the latest `main` branch receives fixes.

## Reporting a vulnerability

Do not open a public issue for security problems.

Email **abhay.jithendra@gmail.com** with:

- a short description of the problem,
- steps to reproduce it,
- the version or commit you tested,
- any suggested fix.

You should get a reply within 72 hours. We will agree on a fix and a disclosure date with you before any public write-up.

## Scope and design promises

- API keys are stored only on the user's device, in a private local file, and are never logged or committed.
- The local server binds to `127.0.0.1` only.
- No telemetry. No analytics. No phone-home of any kind.
- Model weights and run data stay on the user's machine.

## Out of scope

- Attacks that need local access to the user's machine or browser.
- Vulnerabilities in third-party model weights, model providers, or the user's browser.
- Prompt injection from content a user deliberately feeds into a scenario, unless it breaks the boundaries above.
