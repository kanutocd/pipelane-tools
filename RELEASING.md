# Releasing

Versions on crates.io are permanent: a release can be yanked, not replaced.

1. CI is green on the commit to release, and the `Bench` workflow has run.
2. Date the version in `CHANGELOG.md` and update the status line in `README.md`.
3. `cargo publish --workspace --dry-run --locked` passes (Cargo 1.90 or later).
4. Publish the library, then the binaries:

   ```sh
   cargo publish --locked -p pipelane-tools-core
   cargo publish --locked -p pipelane-cat
   cargo publish --locked -p pipelane-grep
   cargo publish --locked -p pipelane-stat
   ```

5. Check `cargo install --locked pipelane-cat pipelane-grep pipelane-stat`.
6. Tag the commit `v<version>` and push the tag.
7. Tick Phase 5 in `docs/plan.md`.
