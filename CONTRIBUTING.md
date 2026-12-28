# Contributing

You need Rust 1.85 or newer.

```sh
scripts/check.sh          # formatting, lints, tests, docs; needs Python 3
cargo run -p pipelane-grep
```

- Scope lives in `docs/plan.md`. To change it, add an entry to `docs/decisions.md` first.
- Keep pull requests to one phase or one fix, with tests.
- Commit messages follow Conventional Commits (`feat:`, `fix:`, `docs:`).
- AI-assisted changes follow the same rules; agents also read `AGENTS.md`.
