#!/usr/bin/env sh
# Run the example on a synthetic log and compare. Uses the pl- tools on PATH.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
gzip -c "$here/fixtures/sshd.log" > "$tmp/sshd.log.gz"
sh "$here/run.sh" "$tmp/sshd.log.gz" > "$tmp/out"
if diff -u "$here/expected.txt" "$tmp/out"; then
    echo "ok: the openssh example matches expected.txt"
else
    echo "FAILED: the openssh example differs from expected.txt" >&2
    exit 1
fi

