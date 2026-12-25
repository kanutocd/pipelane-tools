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
6. Tag the commit `v<version>` and push the tag. `release.yml` builds the binaries and drafts a GitHub release.
7. Publish the draft (see below), then tick the phase in `docs/plan.md`.

## Binaries

For a tag pushed before `release.yml` existed (`v0.1.0`), start the `Release` workflow by hand and give it the tag. It builds that tag's source. The build attestation names the commit that ran the workflow, not the tag.

1. The `Release` workflow is green. Each build job unpacked its archive and ran all three tools.
2. Check the draft: five archives, `SHA256SUMS`, `pipelane-tools.rb` and `pipelane-tools.json`.
3. Publish it.
4. Copy `pipelane-tools.rb` to `Formula/` in the `kanutocd/homebrew-tap` repository, and `pipelane-tools.json` to `bucket/` in `kanutocd/scoop-bucket`.
5. Check an install each way, and run a tool from it:

   ```sh
   cargo binstall pipelane-grep                                # any platform
   brew install kanutocd/tap/pipelane-tools                    # macOS, Linux
   scoop bucket add kanutocd https://github.com/kanutocd/scoop-bucket
   scoop install kanutocd/pipelane-tools                       # Windows
   ```
