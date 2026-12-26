# Changelog

## Unreleased

- `pl-stat` reads a large plain file on several lanes.
- `pl-grep` does too, except with `-n` or `-m`.

- `pl-grep` searches whole blocks instead of one line at a time, which is faster.
- Prebuilt binaries for Linux, macOS and Windows, a Homebrew formula and a Scoop manifest.

## 0.1.0 - 2026-12-25

First release.

- `pl-cat`: print plain and gzip files, decompressed in parallel.
- `pl-grep`: search them, with `-i`, `-F`, `-n`, `-c`, `-l`, `-m`, `-q` and `-h`.
- `pl-stat`: count, sum, average, minimum, maximum and percentiles, by field.
- All three keep input order by default and take `--unordered`, `--rotated` and `-j`.
- On Windows, `*` and `?` in file arguments are expanded.
