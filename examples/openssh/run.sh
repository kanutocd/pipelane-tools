#!/usr/bin/env sh
# Who is guessing SSH passwords? run.sh [LOG...]
set -eu
if [ "$#" -eq 0 ]; then
    set -- "$(dirname "$0")/data/OpenSSH_2k.log"
fi
for file in "$@"; do
    [ -f "$file" ] || { echo "no file $file; run fetch.sh first" >&2; exit 2; }
done

echo "## Failed passwords"
pl-grep -h 'Failed password' "$@" | pl-stat 'count'

echo
echo "## The ten addresses that failed most"
pl-grep -h 'Failed password' "$@" |
    pl-grep -o '([0-9]{1,3}\.){3}[0-9]{1,3}' |
    pl-stat --raw 'count by line' |
    tail -n +2 | sort -k2,2nr -k1,1 | head -n 10
