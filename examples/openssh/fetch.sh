#!/usr/bin/env sh
# Download the 2,000-line OpenSSH sample from Loghub.
set -eu
dir="$(dirname "$0")/data"
mkdir -p "$dir"
if [ ! -f "$dir/OpenSSH_2k.log" ]; then
    curl -fsSL --retry 3 -o "$dir/OpenSSH_2k.log.part" \
        https://raw.githubusercontent.com/logpai/loghub/master/OpenSSH/OpenSSH_2k.log
    mv "$dir/OpenSSH_2k.log.part" "$dir/OpenSSH_2k.log"
fi
