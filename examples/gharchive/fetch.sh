#!/usr/bin/env sh
# Download one day of GH Archive: fetch.sh [YYYY-MM-DD]
set -eu
day=${1:-2015-01-01}
dir="$(dirname "$0")/data"
mkdir -p "$dir"
hour=0
while [ "$hour" -le 23 ]; do
    name="$day-$hour.json.gz"
    if [ ! -f "$dir/$name" ]; then
        curl -fsSL --retry 3 -o "$dir/$name.part" "https://data.gharchive.org/$name"
        mv "$dir/$name.part" "$dir/$name"
    fi
    hour=$((hour + 1))
done
