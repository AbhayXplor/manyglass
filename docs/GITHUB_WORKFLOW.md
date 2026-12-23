# GitHub workflow

Manyglass is developed in the open. The repository history should show how the project grew: decisions, features, fixes, and iterations.

## Branches

- `main` is always working. It is protected: no direct pushes, no force pushes.
- Work happens on short-lived branches:
  - `feat/<name>` — new capability
  - `fix/<name>` — bug fix
  - `docs/<name>` — documentation
  - `chore/<name>` — tooling, CI, dependencies
  - `refactor/<name>` — internal change with no behavior change

## Issues first

- Every non-trivial change starts with an issue (bug or feature).
- Issues use the templates and get labels and a milestone.
- Pull requests link issues with `Closes #12`.

## Commits

- Use Conventional Commits: `type(scope): summary`.
- Types: `feat`, `fix`, `docs`, `chore`, `test`, `refactor`, `perf`, `ci`, `build`.
- Small commits with a clear reason. Do not mix unrelated changes.
- Commit messages must be valid with the AI attribution footer when an AI assistant helps:

```
feat(engine): add seeded scheduler

Short reason for the change.

🤖 Generated with Freebuff

Co-Authored-By: Freebuff <noreply@freebuff.com>
```

## Pull requests

- One topic per PR. Keep them reviewable.
- Fill in the PR template: what changed, why, how it was tested, screenshots for UI changes.
- The PR must pass CI (format, lint, tests, build) before merge.
- Use squash merge with a Conventional Commit title. This keeps `main` linear and readable.
- Delete the branch after merge.

## Labels

| Label | Meaning |
|---|---|
| `type:feature` | New capability |
| `type:bug` | Something is broken |
| `type:docs` | Docs only |
| `type:chore` | Tooling, CI, dependencies |
| `area:engine` | Rust core engine |
| `area:web` | Browser UI and WebGPU worker |
| `area:docs` | Documentation and research |
| `priority:high` / `priority:normal` / `priority:low` | Order of work |
| `good first issue` | Friendly starting point |

## Milestones

Milestones follow [ROADMAP.md](ROADMAP.md): `M0 Foundation`, `M1 Core engine`, `M2 Real models`, `M3 Many runs`, `M4 Scoring`.

## Releases

- Versions follow Semantic Versioning, starting at `0.1.0`.
- Each release gets a Git tag `vX.Y.Z`, a GitHub Release with notes from `CHANGELOG.md`, and prebuilt binaries when the build pipeline supports it.
- Move `Unreleased` entries in `CHANGELOG.md` under the new version number.

## Documentation

- README stays short and current.
- Design changes get a new record in `docs/decisions/` (format: `NNNN-short-title.md`).
- Docs live with the code they describe.

## Security and conduct

- Report security issues privately per [SECURITY.md](../SECURITY.md).
- Follow the [Code of Conduct](../CODE_OF_CONDUCT.md). Be direct, kind, and useful.
