#!/usr/bin/env sh
# Publishes a draft GitHub release, then updates the Homebrew tap and the Scoop
# bucket from it. Safe to run again after a failure. See RELEASING.md.
#
#   publish-release.sh [-y] [TAG]    TAG defaults to the newest version tag
set -eu

repo=kanutocd/pipelane-tools
tap=kanutocd/homebrew-tap
bucket=kanutocd/scoop-bucket

die() {
  echo "$*" >&2
  exit 1
}

usage="usage: publish-release.sh [-y] [TAG]"
yes=
tag=
for arg in "$@"; do
  case $arg in
    -y | --yes) yes=1 ;;
    -*) die "$usage" ;;
    *) [ -z "$tag" ] || die "$usage"; tag=$arg ;;
  esac
done

for tool in gh git curl; do
  command -v "$tool" >/dev/null || die "$tool is not installed"
done

if [ -z "$tag" ]; then
  cd "$(dirname "$0")/.."
  git fetch --quiet --tags origin
  tag=$(git tag --list 'v[0-9]*' --sort=-v:refname | head -n 1)
  [ -n "$tag" ] || die "no version tag found"
fi

gh release view "$tag" --repo "$repo"

for crate in pipelane-tools-core pipelane-cat pipelane-grep pipelane-stat; do
  curl -fsS -A "$repo publish-release.sh" -o /dev/null \
    "https://crates.io/api/v1/crates/$crate/${tag#v}" ||
    die "cannot confirm that $crate ${tag#v} is on crates.io"
done

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"

# Check the manifests before the release becomes public.
gh release download "$tag" --repo "$repo" -p pipelane-tools.rb -p pipelane-tools.json
for file in pipelane-tools.rb pipelane-tools.json; do
  gh attestation verify "$file" --repo "$repo"
done

draft=$(gh release view "$tag" --repo "$repo" --json isDraft --jq .isDraft)
if [ "$draft" = true ]; then
  if [ -z "$yes" ]; then
    printf 'Publish %s and update the tap and bucket? [y/N] ' "$tag"
    read -r answer || answer=
    case $answer in
      y | Y) ;;
      *) die "nothing changed" ;;
    esac
  fi
  gh release edit "$tag" --repo "$repo" --draft=false
else
  echo "$tag is already published; updating the tap and bucket"
fi

gh repo clone "$tap" tap
gh repo clone "$bucket" bucket
mkdir -p tap/Formula bucket/bucket
cp pipelane-tools.rb tap/Formula/
cp pipelane-tools.json bucket/bucket/

for dir in tap bucket; do
  git -C "$dir" add -A
  if git -C "$dir" diff --cached --quiet; then
    echo "$dir is already up to date"
  else
    git -C "$dir" commit -m "pipelane-tools $tag"
    git -C "$dir" push origin HEAD
  fi
done

# Each command names its own path, so that one install does not stand in for
# the other on PATH.
version=${tag#v}
cat <<MESSAGE

Published $tag. To verify the installs, each --version should say $version.

Homebrew:

  brew update && brew upgrade pipelane-tools
  "\$(brew --prefix)/bin/pl-grep" --version

cargo-binstall:

  cargo binstall --force pipelane-cat@$version pipelane-grep@$version pipelane-stat@$version
  "\${CARGO_HOME:-\$HOME/.cargo}/bin/pl-grep" --version

Scoop, on Windows:

  scoop update
  scoop update pipelane-tools
  pl-grep --version
MESSAGE
