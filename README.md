# pipelane-tools

Parallel grep, zcat and stats for rotated gzip logs.

Searching 16 gzip files on 4 CPUs, `pl-grep` took 0.78 s where a `zgrep` loop took 4.97 s, and still printed matches in file order ([benchmarks](#benchmarks)). [Install](#install) with Cargo.

The tools work like their Unix namesakes and are built on [pipelane](https://github.com/kanutocd/pipelane).

**Status:** 0.2.0. All three tools have their v1 features, and `pl-grep` and `pl-stat` share a large plain file between lanes.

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

Each figure is seconds on a GitHub `ubuntu-24.04` runner with 4 CPUs: the median of 5, of JSON log lines that fit in memory and are already cached. Rare and frequent matches are about 0.1% and 70% of lines.

### Gzip files

From [a `Bench` run](https://github.com/kanutocd/pipelane-tools/actions/runs/51913739530) over 1 GiB of text in 16 gzip files. "Similar" means files of equal size; "one big" means the oldest file holds half.

| Searching gzip files  | Similar, rare | Similar, frequent | One big, rare | One big, frequent |
|-----------------------|---------------|-------------------|---------------|-------------------|
| `zgrep` loop          | 4.97          | 4.99              | 4.94          | 5.03              |
| `rg -z --sort path`   | 4.92          | 4.95              | 4.89          | 5.02              |
| `pl-grep`             | 0.78          | 1.18              | 1.48          | 1.91              |
| `rg -z` (unordered)   | 1.49          | 1.87              | 3.07          | 3.44              |
| `pl-grep --unordered` | 0.78          | 1.04              | 1.28          | 1.60              |

| Decompressing and aggregating | Similar | One big |
|-------------------------------|---------|---------|
| `zcat -f`                     | 4.97    | 4.92    |
| `pl-cat`                      | 1.08    | 1.70    |
| `pl-cat --unordered`          | 0.94    | 1.36    |
| `zcat -f \| agrind`           | 95.38   | 123.43  |
| `pl-stat`                     | 4.26    | 7.31    |

`rg -z` decompresses with an external `gzip` process for each file. ripgrep is Ubuntu 24.04's package (14.1.0), and angle-grinder is 0.19.5. Only the counts per group were compared between `pl-stat` and `agrind`, and the data has six groups.

### Uncompressed text

From [a `Bench` run](https://github.com/kanutocd/pipelane-tools/actions/runs/51913734568#summary-160504721699) over 4 GiB of text. The regular expression is `"status":(404|503),"ms":[0-9]{3}\.`.

| 16 files              | Rare literal | Frequent literal | Regular expression |
|-----------------------|--------------|------------------|--------------------|
| `rg`                  | 0.18         | 3.19             | 0.71               |
| `pl-grep --unordered` | 0.23         | 3.80             | 0.82               |
| `rg --sort path`      | 0.48         | 7.51             | 2.00               |
| `pl-grep`             | 0.28         | 4.47             | 0.90               |
| `pl-grep -j1`         | 0.67         | 5.42             | 2.14               |

| One file                          | Rare literal | Frequent literal | Regular expression |
|-----------------------------------|--------------|------------------|--------------------|
| `rg FILE`                         | 0.29         | 5.44             | 1.69               |
| `pl-grep FILE`                    | 0.28         | 2.63             | 0.86               |
| `cat FILE \| rg`                  | 1.69         | 5.79             | 2.26               |
| `cat FILE \| pl-grep`             | 1.68         | 3.40             | 2.21               |
| `cat FILE \| pl-grep --unordered` | 1.72         | 2.99             | 1.83               |

On 16 files, `rg` is ahead when neither tool keeps file order, and `pl-grep` is ahead when both do. On one large file, `pl-grep` shares the file between lanes where `rg` uses one core: they are level on the rare literal, and `pl-grep` takes about half the time on the other two.

`pl-stat` took 14.82 s on the one file, against 40.93 s for 0.1.0, which read it on one lane.

Not measured: data larger than memory, uncached reads, and directory trees. To run the uncompressed cases alone, use `python3 scripts/bench.py --plain-only`.

See [the plan](docs/plan.md) and [contributing](CONTRIBUTING.md).
