# pipelane-tools

Unix-style tools for text streams and many files, built on [pipelane](https://github.com/kanutocd/pipelane).

**Status:** all three tools have their v1 features and are being prepared for their first release.

| Binary    | Job                                                    |
|-----------|--------------------------------------------------------|
| `pl-cat`  | Decompress many files in parallel and emit their lines |
| `pl-grep` | Search plain and gzip files                            |
| `pl-stat` | Summarize lines or JSON Lines                          |

## pl-cat

```sh
pl-cat app.log*                       # like zcat -f, in the order given
pl-cat --rotated -n access.log*       # oldest first, numbered
pl-cat --unordered app.log* | head    # lines as they are read
```

`pl-cat --help` lists the options. Ordered output is what `zcat -f` prints, so a file with no final newline joins the next one. With `--unordered` and several files, `pl-cat` ends such lines instead.

## pl-grep

```sh
pl-grep 'status=(500|502)' app.log*            # files in the order given
pl-grep --rotated ' 500 ' access.log*          # oldest first
pl-grep --unordered timeout app.log* | head    # lines as they are found
pl-grep -ic error app.log*                     # matches per file, ignoring case
```

`pl-grep --help` lists the options. It differs from `zgrep -E` in these ways:

- Patterns use [Rust `regex` syntax](https://docs.rs/regex/latest/regex/#syntax), which has no back-references, for example.
- Binary files are printed like text, not summarized as `binary file matches`.
- A line longer than 64 MiB is skipped and reported.
- `-q` with a match exits 0 even if another file failed, as `grep` does.
- `-l` names standard input `(standard input)`, as `grep` does.

## pl-stat

```sh
pl-stat count access.jsonl
pl-stat 'count, avg(ms), p95(ms) by path' access.jsonl
pl-grep -h '"status":500' *.jsonl | pl-stat --json 'count by path'
```

- `count` alone counts any lines. Fields need JSON Lines, and `a.b` reads nested objects.
- A line that is not JSON, or lacks a field or has the wrong type in one, is left out of every aggregate. The number left out goes to stderr.
- `pNN` is within 1% of the nearest-rank value.
- Rows are sorted by group: null, booleans, numbers, then strings. In the table, a null and the string `null` look the same; `--json` tells them apart.
- More than 10,000 groups is an error unless `--max-groups` raises the limit.

## Install

After the first release:

```sh
cargo install --locked pipelane-cat pipelane-grep pipelane-stat
```

The minimum supported Rust version is 1.85.

## Gzip input

Gzip is detected by content, not by name, and files of several members are read in full. Zero padding after the stream is ignored. Any other trailing data is reported as an error, unlike `zcat -f`, which copies it through. What could be read from a damaged file is still used.

On a Windows console, bytes that are not UTF-8 are shown as `�`. Pipes and files get them unchanged.

## Benchmarks

`python3 scripts/bench.py` compares the tools with `zgrep`, `rg -z`, `zcat` and `angle-grinder`, and checks their output. The `Bench` workflow runs it on GitHub. 

From [one `Bench` run](https://github.com/kanutocd/pipelane-tools/actions/runs/51692037066#summary-159792562977) on a GitHub `ubuntu-24.04` runner with 4 CPUs: 1 GiB of JSON log lines in 16 gzip files, median of 5, in seconds. "Similar" means files of equal size; "one big" means the oldest file holds half.

| Searching gzip files | Similar, rare | Similar, frequent | One big, rare | One big, frequent |
|---|---|---|---|---|
| `zgrep` loop | 4.47 | 4.48 | 4.39 | 4.43 |
| `rg -z --sort path` | 4.44 | 4.46 | 4.28 | 4.30 |
| `pl-grep` | 0.83 | 1.27 | 1.57 | 1.87 |
| `rg -z` (unordered) | 1.33 | 1.69 | 2.73 | 3.02 |
| `pl-grep --unordered` | 0.83 | 1.02 | 1.36 | 1.47 |

| Decompressing and aggregating | Similar | One big |
|---|---|---|
| `zcat -f` | 4.58 | 4.37 |
| `pl-cat` | 1.29 | 1.68 |
| `pl-cat --unordered` | 0.77 | 1.13 |
| `zcat -f \| agrind` | 73.69 | 89.41 |
| `pl-stat` | 3.39 | 6.29 |

Rare and frequent matches are about 0.1% and 70% of lines. The comparison is about many gzip files only: it says nothing about plain text, directory trees or complex patterns. `rg -z` decompresses with an external `gzip` process for each file. ripgrep is Ubuntu 24.04's package, and angle-grinder is 0.19.5. Only the counts per group were compared between `pl-stat` and `agrind`, and the data has six groups.

See [the plan](docs/plan.md) and [contributing](CONTRIBUTING.md).
