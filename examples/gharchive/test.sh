#!/usr/bin/env sh
# Run the example on synthetic events and compare. Uses the pl- tools on PATH.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
for file in "$here"/fixtures/*.json; do
    gzip -c "$file" > "$tmp/$(basename "$file").gz"
done
sh "$here/run.sh" "$tmp" > "$tmp/out"
diff -u "$here/expected.txt" "$tmp/out"
