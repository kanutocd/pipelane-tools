# Decisions

Newest last. Add an entry for any change to `plan.md`.

## 2026-12-23: plan locked

- Crates are prefixed `pipelane-`, binaries `pl-`. The library is `pipelane-tools-core`.
- Tools are ordered by default and take `--unordered`.
- Files are read in the given order; `--rotated` sorts by rotation age.
- `pl-stat` takes one expression: aggregates, then an optional `by`.
- MSRV 1.85. Crates stay `publish = false` until Phase 5.

## Open, settled by Phase 0

- How ordered mode stays parallel: per-file buffering with spill to disk, or a pipelane change.
