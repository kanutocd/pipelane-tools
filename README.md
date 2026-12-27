# pipelane-tools

[![Crates.io](https://img.shields.io/crates/v/pipelane-cat?label=pl-cat&logo=rust&logoColor=orange&color=B7410E)](https://crates.io/crates/pipelane-cat) [![Crates.io](https://img.shields.io/crates/v/pipelane-grep?label=pl-grep&logo=rust&logoColor=orange&color=B7410E)](https://crates.io/crates/pipelane-grep) [![Crates.io](https://img.shields.io/crates/v/pipelane-stat?label=pl-stat&logo=rust&logoColor=orange&color=B7410E)](https://crates.io/crates/pipelane-stat) [![MSRV](https://img.shields.io/crates/msrv/pipelane-grep?logo=rust&logoColor=orange&color=B7410E)](https://crates.io/crates/pipelane-grep) [![docs.rs](https://img.shields.io/docsrs/pipelane-tools-core?logo=rust&color=B7410E&logoColor=orange)](https://docs.rs/pipelane-tools-core) [![CI](https://img.shields.io/github/actions/workflow/status/kanutocd/pipelane-tools/ci.yml?logo=github&label=CI)](https://github.com/kanutocd/pipelane-tools/actions/workflows/ci.yml) [![GitHub License](https://img.shields.io/github/license/kanutocd/pipelane-tools?logoColor=white&logo=opensourceinitiative)](LICENSE)

Parallel grep, zcat and stats for rotated gzip logs.

Searching 16 gzip files on 4 CPUs, `pl-grep` took 0.77 s where a `zgrep` loop took 5.00 s, and still printed matches in file order ([benchmarks](#benchmarks)). [Install](#install) with Cargo.

The tools work like their Unix namesakes and are built on [pipelane](https://github.com/kanutocd/pipelane).

**Status:** 0.3.0. All three tools search whole directories with `-r`, and `pl-grep` and `pl-stat` share a large plain file between lanes.

| Binary    | Job                                                    |
|-----------|--------------------------------------------------------|
| `pl-cat`  | Decompress many files in parallel and emit their lines |
| `pl-grep` | Search plain and gzip files                            |
| `pl-stat` | Summarize lines or JSON Lines                          |

## Directories

With `-r`, all three tools read every file under a directory, hidden ones included, in path order. No `find` or `xargs` is needed.

```sh
pl-grep -r error /var/log
pl-stat -r --include '*.jsonl' 'count by path' logs/
pl-cat -r --rotated logs/ | wc -l
```

- With no file argument, `-r` reads the current directory.
- `--include GLOB` keeps only walked files whose name matches, and may be repeated.
- `pl-grep` and `pl-stat` skip binary files that the walk finds; `pl-cat` copies them.
- Links met during the walk are not followed. There are no ignore rules: for source trees, use `rg`.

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
- A binary file that is named is printed like text, not summarized as `binary file matches`.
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

### At a glance

How `pl-cat`, `pl-grep` and `pl-stat` did against the tool usually used for the job, on 4 CPUs. A range covers the cases in the tables below.

| Job | Compared with | The `pl-` tool was |
|---|---|---|
| Search 16 gzip files, in file order | `zgrep` loop | **2.6–6.5× faster** |
| Search 16 gzip files, in file order | `rg -z --sort path` | **2.6–6.4× faster** |
| Search 16 gzip files, any order | `rg -z` | **1.8–2.4× faster** |
| Decompress 16 gzip files, in order | `zcat -f` | **2.9–4.6× faster** |
| Aggregate 16 gzip files of JSON | `zcat -f \| agrind` | **21–26× faster** |
| Search 16 plain files, in file order | `rg --sort path` | **1.7–2.2× faster** |
| Search 16 plain files, any order | `rg` | 1.2–1.3× slower |
| Search one plain file, rare literal | `rg` | level (0.28 s and 0.29 s) |
| Search one plain file, frequent literal or regex | `rg` | **2.0–2.1× faster** |
| Search 20,000 small files with `-r` | `grep -r` | 3.3–4.6× slower |

### Gzip files

From [a `Bench` run](https://github.com/kanutocd/pipelane-tools/actions/runs/52048301709) of 0.3.0 over 1 GiB of text in 16 gzip files. "Similar" means files of equal size; "one big" means the oldest file holds half.

| Searching gzip files  | Similar, rare | Similar, frequent | One big, rare | One big, frequent |
|-----------------------|---------------|-------------------|---------------|-------------------|
| `zgrep` loop          | 5.00          | 5.02              | 5.00          | 5.04              |
| `rg -z --sort path`   | 4.94          | 5.02              | 4.93          | 4.99              |
| `pl-grep`             | 0.77          | 1.17              | 1.48          | 1.94              |
| `rg -z` (unordered)   | 1.49          | 1.87              | 3.09          | 3.45              |
| `pl-grep --unordered` | 0.79          | 1.05              | 1.29          | 1.59              |

| Decompressing and aggregating | Similar | One big |
|-------------------------------|---------|---------|
| `zcat -f`                     | 4.94    | 4.97    |
| `pl-cat`                      | 1.07    | 1.71    |
| `pl-cat --unordered`          | 0.94    | 1.40    |
| `zcat -f \| agrind`           | 108.86  | 148.78  |
| `pl-stat`                     | 4.21    | 7.24    |

`rg -z` decompresses with an external `gzip` process for each file. ripgrep is Ubuntu 24.04's package (14.1.0), and angle-grinder is 0.19.5. Only the counts per group were compared between `pl-stat` and `agrind`, and the data has six groups.

### Many small files

From the same run, over 20,000 small JSON logs. **`grep -r` and `rg` are much faster here.** The fix in 0.3.0 for ordered output over many files made `pl-grep` and `pl-cat` about four times as fast as 0.2.0 when the files are named.

| 20,000 small files           | Seconds |
|------------------------------|---------|
| `grep -r`, search            | 0.07    |
| `rg`, search                 | 0.06    |
| `rg --sort path`, search     | 0.14    |
| `pl-grep -r`                 | 0.32    |
| `pl-grep -r --unordered`     | 0.23    |
| `pl-grep`, files named       | 0.25    |
| `pl-grep` 0.2.0, files named | 1.14    |
| `find \| sort \| xargs cat`  | 0.07    |
| `pl-cat -r`                  | 0.19    |
| `pl-cat`, files named        | 0.17    |
| `pl-cat` 0.2.0, files named  | 0.70    |
| `pl-stat -r`                 | 0.36    |
| `pl-stat`, files named       | 0.31    |

### Uncompressed text

From [a `Bench` run](https://github.com/kanutocd/pipelane-tools/actions/runs/51913734568#summary-160504721699) over 4 GiB of text, made before 0.3.0. In the 1 GiB run above, 0.3.0 and 0.2.0 were within 0.02 s of each other on plain files. The regular expression is `"status":(404|503),"ms":[0-9]{3}\.`.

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

Not measured: data larger than memory, uncached reads, and directory trees larger than the one above. To run the uncompressed cases alone, use `python3 scripts/bench.py --plain-only`.

See [the plan](docs/plan.md) and [contributing](CONTRIBUTING.md).
