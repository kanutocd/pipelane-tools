#!/usr/bin/env sh
# Download July 1995 of the NASA Kennedy Space Center web server log, 20 MB.
set -eu
dir="$(dirname "$0")/data"
file=NASA_access_log_Jul95.gz
mkdir -p "$dir"
if [ -f "$dir/$file" ]; then
    exit 0
fi
# The Internet Traffic Archive first, then a copy of it on GitHub.
for url in \
    "https://ita.ee.lbl.gov/traces/$file" \
    "https://raw.githubusercontent.com/greymd/NASA-HTTP/main/$file"; do
    if curl -fL --retry 2 --connect-timeout 20 -o "$dir/$file.part" "$url" &&
        gzip -t "$dir/$file.part"; then
        mv "$dir/$file.part" "$dir/$file"
        exit 0
    fi
done
echo "could not download $file" >&2
exit 1
