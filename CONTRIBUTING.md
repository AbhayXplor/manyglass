# Contributing to Manyglass

Thanks for helping. This project values small, clear changes and a readable history.

## Quick start for contributors

1. Open an issue (bug or feature) before large work. Small fixes can go straight to a pull request.
2. Create a short-lived branch from `main`:
   - `feat/<short-name>` for features
   - `fix/<short-name>` for bug fixes
   - `docs/<short-name>` for documentation
   - `chore/<short-name>` for maintenance
3. Commit in small steps using [Conventional Commits](https://www.conventionalcommits.org/):
   - `feat(engine): add seeded scheduler`
   - `fix(store): keep empty runs from growing`
   - `docs(readme): clarify BYOK flow`
4. Open a pull request. Fill in the template. Link the issue.
5. Wait for CI and a review. Pull requests are squash-merged.

Read [docs/GITHUB_WORKFLOW.md](docs/GITHUB_WORKFLOW.md) for the full process.

## Development setup

Requirements:

- Rust (stable) with `cargo`, `rustfmt`, and `clippy`
- Node.js 22+ (only for the web UI, from M2)
- Git

Build and test (once the Rust workspace exists):

```bash
cargo build
cargo test
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

Windows note: the stable MSVC toolchain and Visual Studio Build Tools are enough.

## What we expect in a pull request

- Focused: one topic per PR.
- Tested: new logic has tests. Bug fixes include a test that failed before.
- Small: prefer several small PRs over one large one.
- Documented: update docs, the changelog entry in `CHANGELOG.md` under `Unreleased`, and design records when a decision changes.
- Clean: no debug prints, no secrets, no model weights, no generated blobs.

## Commit rules

- Use the imperative mood: "add", not "added".
- Keep the subject line under 72 characters.
- Explain *why* in the body when it is not obvious.
- One logical change per commit.

## Code style

- Rust: `rustfmt` defaults, `clippy` clean, small modules, doc comments on public items.
- TypeScript/JS (web): strict mode, no global state, small files.
- Comments explain decisions and constraints, not what the code says.

## Reporting bugs and requesting features

Use the issue templates. Include steps to reproduce, expected and actual results, OS, browser, and the models used.

## Security

Do not open a public issue for security problems. See [SECURITY.md](SECURITY.md).

## License

By contributing, you agree that your contributions are licensed under [Apache-2.0](LICENSE).
