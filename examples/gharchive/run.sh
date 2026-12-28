#!/usr/bin/env sh
# Questions about one day of GitHub events: run.sh [DATA_DIR [YYYY-MM-DD]]
set -eu
data=${1:-"$(dirname "$0")/data"}
day=${2:-2015-01-01}
cd "$data"

# The day's files in hour order; a glob would put 10 before 2.
set --
hour=0
while [ "$hour" -le 23 ]; do
    if [ -f "$day-$hour.json.gz" ]; then set -- "$@" "$day-$hour.json.gz"; fi
    hour=$((hour + 1))
done
if [ "$#" -eq 0 ]; then
    echo "no files for $day in $data; run fetch.sh first" >&2
    exit 2
fi

echo "## Events by type"
pl-stat 'count by type' "$@"

echo
echo "## Pushes and the commits in them"
pl-grep -h '"type":"PushEvent"' "$@" | pl-stat 'count, sum(payload.size), max(payload.size)'

echo
echo "## Pushes in each hour"
# pl-grep exits 1 when nothing matches, which is an answer here.
pl-grep -c '"type":"PushEvent"' "$@" || [ "$?" -eq 1 ]
