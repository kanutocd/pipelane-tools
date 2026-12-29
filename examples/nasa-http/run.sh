#!/usr/bin/env sh
# What did the NASA web server see? run.sh [LOG...]
set -eu
if [ "$#" -eq 0 ]; then
    set -- "$(dirname "$0")/data/NASA_access_log_Jul95.gz"
fi
for file in "$@"; do
    [ -f "$file" ] || { echo "no file $file; run fetch.sh first" >&2; exit 2; }
done

echo "## Responses by status"
pl-grep -ho '" [0-9]{3} ' "$@" |
    pl-grep -o '[0-9]{3}' |
    pl-stat --raw 'count by line order by count desc'

echo
echo "## The ten paths most often not found"
pl-grep -h '" 404 ' "$@" |
    pl-grep -o '"(GET|HEAD|POST) [^ "]+' |
    pl-grep -o '/[^ "]*' |
    pl-stat --raw 'count by line order by count desc limit 10'

echo
echo "## The five busiest hours of the day"
pl-grep -ho '/1995:[0-9]{2}' "$@" |
    pl-grep -o '[0-9]{2}$' |
    pl-stat --raw 'count by line order by count desc limit 5'

# pl-stat takes numbers from JSON Lines only, so awk writes them.
echo
echo "## Size of successful responses, in bytes, by file type"
pl-cat "$@" |
    awk '$(NF-1) == 200 && $NF ~ /^[0-9]+$/ {
        type = "other"
        if (match($7, /\.[A-Za-z0-9]+$/)) type = tolower(substr($7, RSTART + 1))
        printf "{\"type\":\"%s\",\"bytes\":%s}\n", type, $NF
    }' |
    pl-stat 'count, p50(bytes), p95(bytes), p99(bytes), max(bytes) by type order by count desc limit 6'

echo
echo "## The first server error, and the three requests before it"
pl-grep -h -m1 -B3 '" 500 ' "$@"
