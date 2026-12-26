# pipelane-tools

Parallel grep, zcat and stats for rotated gzip logs.

Searching 16 gzip files on 4 CPUs, `pl-grep` took 0.83 s where a `zgrep` loop took 4.47 s, and still printed matches in file order ([benchmarks](#benchmarks)). [Install](#install) with Cargo.

The tools work like their Unix namesakes and are built on [pipelane](https://github.com/kanutocd/pipelane).

**Status:** 0.1.0 is the first release, with the v1 features of all three tools.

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
- A large plain file is searched on several lanes, except with `-n` or `-m`.
- A line longer than 64 MiB is skipped and reported.
- `-q` with a match exits 0 even if another file failed, as `grep` does.
- `-l` names standard input `(standard input)`, as `grep` does.

## pl-stat

```sh
pl-stat count access.jsonl
pl-stat 'count, avg(ms), p95(ms) by path' access.jsonl
pl-grep -h '"status":500' *.jsonl | pl-stat --json 'count by path'
```

- Lanes share a large plain file that is named as an argument. A gzip file is read by one lane.
- `count` alone counts any lines. Fields need JSON Lines, and `a.b` reads nested objects.
- A line that is not JSON, or lacks a field or has the wrong type in one, is left out of every aggregate. The number left out goes to stderr.
- `pNN` is within 1% of the nearest-rank value.
- Rows are sorted by group: null, booleans, numbers, then strings. In the table, a null and the string `null` look the same; `--json` tells them apart.
- More than 10,000 groups is an error unless `--max-groups` raises the limit.

## Install

Prebuilt binaries install all three tools and need no Rust toolchain.

```sh
brew install kanutocd/tap/pipelane-tools    # macOS and Linux
```

```powershell
scoop bucket add kanutocd https://github.com/kanutocd/scoop-bucket    # Windows
scoop install kanutocd/pipelane-tools
```

With [cargo-binstall](https://github.com/cargo-bins/cargo-binstall), on any of them:

```sh
cargo binstall pipelane-cat pipelane-grep pipelane-stat
```

Or download an archive from the [releases page](https://github.com/kanutocd/pipelane-tools/releases). Each release has checksums and build attestations. The Linux binaries need glibc 2.34 or later.

To build from source, with Rust 1.85 or later:

```sh
cargo install --locked pipelane-cat pipelane-grep pipelane-stat
```

## Gzip input

Gzip is detected by content, not by name, and files of several members are read in full. Zero padding after the stream is ignored. Any other trailing data is reported as an error, unlike `zcat -f`, which copies it through. What could be read from a damaged file is still used.

On Windows, the tools expand `*` and `?` in file arguments themselves. On a Windows console, bytes that are not UTF-8 are shown as `�`. Pipes and files get them unchanged.

## Benchmarks

`python3 scripts/bench.py` compares the tools with `zgrep`, `rg -z`, `zcat` and `angle-grinder`, and checks their output. The `Bench` workflow runs it on GitHub.

From [one `Bench` run](https://github.com/kanutocd/pipelane-tools/actions/runs/51692037066#summary-159792562977) on a GitHub `ubuntu-24.04` runner with 4 CPUs: 1 GiB of JSON log lines in 16 gzip files, median of 5, in seconds. "Similar" means files of equal size; "one big" means the oldest file holds half.

| Searching gzip files  | Similar, rare | Similar, frequent | One big, rare | One big, frequent |
|-----------------------|---------------|-------------------|---------------|-------------------|
| `zgrep` loop          | 4.47          | 4.48              | 4.39          | 4.43              |
| `rg -z --sort path`   | 4.44          | 4.46              | 4.28          | 4.30              |
| `pl-grep`             | 0.83          | 1.27              | 1.57          | 1.87              |
| `rg -z` (unordered)   | 1.33          | 1.69              | 2.73          | 3.02              |
| `pl-grep --unordered` | 0.83          | 1.02              | 1.36          | 1.47              |

| Decompressing and aggregating | Similar | One big |
|-------------------------------|---------|---------|
| `zcat -f`                     | 4.58    | 4.37    |
| `pl-cat`                      | 1.29    | 1.68    |
| `pl-cat --unordered`          | 0.77    | 1.13    |
| `zcat -f \| agrind`           | 73.69   | 89.41   |
| `pl-stat`                     | 3.39    | 6.29    |

Rare and frequent matches are about 0.1% and 70% of lines. These figures are about many gzip files. Uncompressed text is covered below, and directory trees are not measured. `rg -z` decompresses with an external `gzip` process for each file. ripgrep is Ubuntu 24.04's package, and angle-grinder is 0.19.5. Only the counts per group were compared between `pl-stat` and `agrind`, and the data has six groups.

### Uncompressed text

**`rg` is usually the faster tool for rare matches and regular expressions**, by up to about 9 times on one large file. `pl-grep` was ahead for frequent matches in ordered output. With the regular expression on 16 files, ordered, the two were close.

Each cell is seconds on the GitHub runner of [a plain-text `Bench` run](https://github.com/kanutocd/pipelane-tools/actions/runs/51713064112#summary-159861551445) / on a second machine. Both are Linux x86_64 with 4 CPUs and ripgrep 14.1.0, with 1 GiB of text and the median of 5.

| 16 files              | Rare literal | Frequent literal | Regular expression |
|-----------------------|--------------|------------------|--------------------|
| `rg`                  | 0.06 / 0.15  | 0.63 / 0.51      | 0.23 / 0.20        |
| `pl-grep --unordered` | 0.34 / 0.41  | 0.57 / 0.60      | 0.60 / 0.63        |
| `rg --sort path`      | 0.15 / 0.24  | 1.99 / 2.61      | 0.66 / 0.87        |
| `pl-grep`             | 0.36 / 0.45  | 1.19 / 1.38      | 0.61 / 0.79        |
| `pl-grep -j1`         | 0.80 / 1.18  | 1.28 / 1.80      | 1.40 / 1.96        |

| One file                          | Rare literal | Frequent literal | Regular expression |
|-----------------------------------|--------------|------------------|--------------------|
| `rg FILE`                         | 0.09 / 0.17  | 1.52 / 1.75      | 0.56 / 0.77        |
| `pl-grep FILE`                    | 0.80 / 1.21  | 1.22 / 1.66      | 1.40 / 2.02        |
| `cat FILE \| rg`                  | 0.56 / 0.45  | 1.66 / 2.11      | 0.75 / 0.92        |
| `cat FILE \| pl-grep`             | 0.92 / 1.08  | 1.13 / 1.31      | 1.31 / 1.61        |
| `cat FILE \| pl-grep --unordered` | 0.64 / 0.76  | 0.86 / 1.04      | 0.99 / 1.39        |

The regular expression is `"status":(404|503),"ms":[0-9]{3}\.`. `pl-grep` searches a file given as an argument on one core, and splits only standard input across lanes. To run these cases alone, use `python3 scripts/bench.py --plain-only`.

See [the plan](docs/plan.md) and [contributing](CONTRIBUTING.md).
