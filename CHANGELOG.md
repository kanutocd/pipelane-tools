# Changelog

## 0.1.0 (unreleased)

First release.

- `pl-cat`: print plain and gzip files, decompressed in parallel.
- `pl-grep`: search them, with `-i`, `-F`, `-n`, `-c`, `-l`, `-m`, `-q` and `-h`.
- `pl-stat`: count, sum, average, minimum, maximum and percentiles, by field.
- All three keep input order by default and take `--unordered`, `--rotated` and `-j`.
- On Windows, `*` and `?` in file arguments are expanded.
