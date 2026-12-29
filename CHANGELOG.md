# Changelog

## 0.7.0 - 2026-12-29

Context lines.

- An example on the NASA web server log.
- `pl-grep -A`, `-B`, `-C` and `--no-group-separator` print context lines, as GNU `grep` does. A file is then searched on one lane, and `--unordered` output is ordered.

## 0.6.0 - 2026-12-29

Investigations on public data.

- `pl-grep -v` selects the lines that do not match.
- `pl-grep -o` prints each non-empty match on its own line. Where alternatives overlap it takes the first that matches, not the longest as `grep` does.
- `pl-stat --raw` reads lines as text, in the field `line`.
- `order by` and `limit` in `pl-stat` expressions.
- Examples on a day of GitHub events and on an OpenSSH log.
- `--help` of all three tools is laid out with examples, and each crate README shows it.
- Known slowdown: `pl-grep` searches of plain files with frequent matches take about 3–5% longer than in 0.5.0, from the change that added `-v` and `-o`.

## 0.5.0 - 2026-12-28

Name filters.

- `--exclude GLOB` and `--exclude-dir GLOB` for all three tools.
- **Changed:** `--include` now applies to named files too, and no longer needs `-r`. In 0.3 and 0.4, `-r --include '*.txt' a.log logs` read `a.log`; now it does not.
- **Changed in `pipelane-tools-core`:** `walk::Include` is now `walk::Filter`, and `walk::walk` also takes whether to recurse.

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
