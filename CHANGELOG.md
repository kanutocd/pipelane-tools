# Changelog

## 0.4.0 - 2026-12-28

Many small files.

- Faster on many small files: each is read with fewer calls and no new buffer.
- `pl-grep` with ordered output is faster on many small files: lanes take them in groups.

## 0.3.0 - 2026-12-27

Directory search.

- `-r` for all three tools. `pl-grep` and `pl-stat` skip the binary files a walk finds; `pl-cat` copies them.
- `--include GLOB` keeps only the walked files whose name matches.
- Fixed: ordered output was very slow over many small files (since 0.2.0).

## 0.2.0 - 2026-12-26

Large plain files, and prebuilt binaries.

- `pl-grep` and `pl-stat` read a large plain file on several lanes. `pl-grep` does not when given `-n` or `-m`.
- `pl-grep` searches whole blocks instead of one line at a time, which is faster.
- `pl-grep` and `pl-cat` no longer let lanes run far ahead of a slow output, which filled the memory budget and spilled to disk.
- Prebuilt binaries for Linux, macOS and Windows, a Homebrew formula and a Scoop manifest.

## 0.1.0 - 2026-12-25

First release.

- `pl-cat`: print plain and gzip files, decompressed in parallel.
- `pl-grep`: search them, with `-i`, `-F`, `-n`, `-c`, `-l`, `-m`, `-q` and `-h`.
- `pl-stat`: count, sum, average, minimum, maximum and percentiles, by field.
- All three keep input order by default and take `--unordered`, `--rotated` and `-j`.
- On Windows, `*` and `?` in file arguments are expanded.
