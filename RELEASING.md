# Releasing

Versions on crates.io are permanent: a release can be yanked, not replaced.

Pushing a `v<version>` tag runs `release.yml`, which publishes the crates and drafts a GitHub release. No crates.io API token is stored: the workflow uses [trusted publishing](https://crates.io/docs/trusted-publishing).

1. CI is green on the commit to release, and the `Bench` workflow has run.
2. Set the version in `Cargo.toml` and `Cargo.lock`, and date it in `CHANGELOG.md`. Refresh the benchmark tables in `README.md`; speed figures are kept nowhere else.
3. Tag that commit `v<version>` and push the tag. The workflow checks that the tag matches the workspace version, runs CI and builds the binaries.
4. Approve the `release` environment when the run asks. This publishes `pipelane-tools-core`, then the three binary crates, and installs them from crates.io.
5. Publish the draft release (see below), then tick the phase in `docs/plan.md`.

If publishing fails partway, rerun the failed jobs. Versions already on crates.io are skipped. The draft release does not wait for publishing, so do not publish it until the `Publish to crates.io` and `Install from crates.io` jobs are green.

## One-time setup

- In the GitHub repository, create an environment named `release`. Add yourself as a required reviewer and allow only tags matching `v*`.
- On crates.io, add a trusted publisher to each of the four crates: owner `kanutocd`, repository `pipelane-tools`, workflow `release.yml`, environment `release`.
- After the first release made this way, revoke the old API token. Each crate can also be set to require trusted publishing.

A new crate must be published once with an API token before it can have a trusted publisher. Add it to the list in `release.yml` too.

## Binaries

For a tag pushed before `release.yml` existed (`v0.1.0`), start the `Release` workflow by hand and give it the tag. It builds that tag's source and drafts the release, but publishes nothing to crates.io. The build attestation names the commit that ran the workflow, not the tag.

1. The `Release` workflow is green. Each build job unpacked its archive and ran all three tools.
2. Check the draft: five archives, `SHA256SUMS`, `pipelane-tools.rb` and `pipelane-tools.json`.
3. Run `sh scripts/publish-release.sh`, or give it a tag: `sh scripts/publish-release.sh v0.4.0`. It checks that the crates are on crates.io and verifies the manifests, asks before publishing the draft, then copies `pipelane-tools.rb` to `Formula/` in `kanutocd/homebrew-tap` and `pipelane-tools.json` to `bucket/` in `kanutocd/scoop-bucket`. It needs a signed-in `gh` that can push to all three repositories (`gh auth setup-git` lets `git push` use that sign-in).
4. Check an install each way, and run a tool from it. The script ends by printing the commands for an upgrade; for a first install:

   ```sh
   cargo binstall pipelane-grep                                # any platform
   brew install kanutocd/tap/pipelane-tools                    # macOS, Linux
   scoop bucket add kanutocd https://github.com/kanutocd/scoop-bucket
   scoop install kanutocd/pipelane-tools                       # Windows
   ```

   For Scoop, run the `Scoop` workflow (`gh workflow run scoop.yml`), which installs from the bucket on Windows.
