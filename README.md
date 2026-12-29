# pipelane-tools

[![Crates.io](https://img.shields.io/crates/v/pipelane-cat?label=pl-cat&logo=rust&logoColor=orange&color=B7410E)](https://crates.io/crates/pipelane-cat) [![Crates.io](https://img.shields.io/crates/v/pipelane-grep?label=pl-grep&logo=rust&logoColor=orange&color=B7410E)](https://crates.io/crates/pipelane-grep) [![Crates.io](https://img.shields.io/crates/v/pipelane-stat?label=pl-stat&logo=rust&logoColor=orange&color=B7410E)](https://crates.io/crates/pipelane-stat) [![MSRV](https://img.shields.io/crates/msrv/pipelane-grep?logo=rust&logoColor=orange&color=B7410E)](https://crates.io/crates/pipelane-grep) [![docs.rs](https://img.shields.io/docsrs/pipelane-tools-core?logo=rust&color=B7410E&logoColor=orange)](https://docs.rs/pipelane-tools-core) [![CI](https://img.shields.io/github/actions/workflow/status/kanutocd/pipelane-tools/ci.yml?logo=github&label=CI)](https://github.com/kanutocd/pipelane-tools/actions/workflows/ci.yml) [![GitHub License](https://img.shields.io/github/license/kanutocd/pipelane-tools?logoColor=white&logo=opensourceinitiative)](LICENSE)

Parallel grep, zcat and stats for rotated gzip logs.

`pl-grep` searches many files at once and still prints matches in file order ([benchmarks](#benchmarks)). [Install](#install) with Cargo or a prebuilt binary.

The tools work like their Unix namesakes and are built on [pipelane](https://github.com/kanutocd/pipelane).

All three tools search whole directories with `-r`, `pl-grep` and `pl-stat` share a large plain file between lanes, ordered `pl-grep` takes small files in groups, and all three filter files by name.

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
- `pl-grep` and `pl-stat` skip binary files that the walk finds; `pl-cat` copies them.
- Links met during the walk are not followed. There are no ignore rules: for source trees, use `rg`.

## Name filters

All three tools take the same filters. They apply to files named as arguments as well as to files found with `-r`, but never to stdin.

```sh
pl-grep --exclude '*.gz' error app.log*
pl-grep -r --include '*.log*' --exclude-dir old error /var/log
```

- `--include GLOB` and `--exclude GLOB` match the file name, not the path. Both may be repeated.
- `--exclude` wins over `--include`, whatever their order. In `grep` the order decides.
- A file that is left out is skipped without a message, even if it does not exist. GNU `grep` still reports a missing one.
- `--exclude-dir GLOB` needs `-r`, and may be repeated. It also applies to a directory you name, but never to `.`.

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
pl-grep -v healthcheck app.log*                # lines that do not match
pl-grep -ho 'req-[0-9a-f]+' app.log*           # only the matches
pl-grep -C3 panic app.log*                      # with 3 lines around each
```

`pl-grep --help` lists the options. It differs from `zgrep -E` in these ways:

- Patterns use [Rust `regex` syntax](https://docs.rs/regex/latest/regex/#syntax), which has no back-references, for example.
- With `-o`, of overlapping alternatives the first one wins, not the longest: `a|ab` prints `a`.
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
pl-grep -ho '[0-9]+ms' app.log* | pl-stat --raw 'count by line'    # text, not JSON
pl-stat 'count by path order by count desc limit 10' *.jsonl     # top ten
```

- Lanes share a large plain file. A gzip file is read by one lane.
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

## Examples

Questions answered on public data, each with a script to fetch it:

| Example | Data | Shows |
|---|---|---|
| [What happened on GitHub?](examples/gharchive/README.md) | a day of GH Archive events | `pl-stat` on JSON Lines |
| [Who is guessing SSH passwords?](examples/openssh/README.md) | an OpenSSH log from Loghub | `pl-grep -o`, `pl-stat --raw` |
| [What did the NASA web server see?](examples/nasa-http/README.md) | a month of web access logs | percentiles by file type, context lines |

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
| Search 16 gzip files, in file order | `zgrep` loop | **2.4–6.9× faster** |
| Search 16 gzip files, in file order | `rg -z --sort path` | **2.4–6.9× faster** |
| Search 16 gzip files, any order | `rg -z` | **2.0–2.7× faster** |
| Decompress 16 gzip files, in order | `zcat -f` | **2.7–3.6× faster** |
| Aggregate 16 gzip files of JSON | `zcat -f \| agrind` | **14–20× faster** |
| Search 16 plain files, in file order | `rg --sort path` | **1.6–3.8× faster** |
| Search 16 plain files, any order | `rg` | from 1.4× slower to 1.1× faster |
| Search one plain file, rare literal | `rg` | **1.1× faster** |
| Search one plain file, frequent literal or regex | `rg` | **1.9–3.2× faster** |
| Search 20,000 small files with `-r` | `grep -r` | 1.4× slower |

### Gzip files

From [a `Bench` run](https://github.com/kanutocd/pipelane-tools/actions/runs/52487127265) of 0.7.0 over 1 GiB of text in 16 gzip files. "Similar" means files of equal size; "one big" means the oldest file holds half.

| Searching gzip files  | Similar, rare | Similar, frequent | One big, rare | One big, frequent |
|-----------------------|---------------|-------------------|---------------|-------------------|
| `zgrep` loop          | 4.91          | 4.97              | 4.93          | 4.96              |
| `rg -z --sort path`   | 4.87          | 4.93              | 4.90          | 4.97              |
| `pl-grep`             | 0.71          | 1.33              | 1.39          | 2.04              |
| `rg -z` (unordered)   | 1.87          | 2.08              | 3.30          | 3.60              |
| `pl-grep --unordered` | 0.71          | 1.04              | 1.22          | 1.58              |

| Decompressing and aggregating | Similar | One big |
|-------------------------------|---------|---------|
| `zcat -f`                     | 5.03    | 4.96    |
| `pl-cat`                      | 1.39    | 1.81    |
| `pl-cat --unordered`          | 0.83    | 1.28    |
| `zcat -f \| agrind`           | 86.60   | 105.59  |
| `pl-stat`                     | 4.30    | 7.73    |

`rg -z` decompresses with an external `gzip` process for each file. ripgrep is Ubuntu 24.04's package (14.1.0), and angle-grinder is 0.19.5. Only the counts per group were compared between `pl-stat` and `agrind`, and the data has six groups.

### Many small files

From the same run, over 20,000 small JSON logs. **`grep -r` and unsorted `rg` are still faster here.** With the files named, `pl-grep` and `pl-stat` were within 0.01 s of 0.6.0. `pl-cat` has not changed since then, so its 0.04 s difference is run-to-run noise.

| 20,000 small files           | Seconds |
|------------------------------|---------|
| `grep -r`, search            | 0.14    |
| `rg`, search                 | 0.11    |
| `rg --sort path`, search     | 0.28    |
| `pl-grep -r`                 | 0.20    |
| `pl-grep -r --unordered`     | 0.17    |
| `pl-grep`, files named       | 0.16    |
| `pl-grep` 0.6.0, files named | 0.16    |
| `find \| sort \| xargs cat`  | 0.16    |
| `pl-cat -r`                  | 0.29    |
| `pl-cat`, files named        | 0.23    |
| `pl-cat` 0.6.0, files named  | 0.27    |
| `pl-stat -r`                 | 0.35    |
| `pl-stat`, files named       | 0.33    |
| `pl-stat` 0.6.0, files named | 0.34    |

### Uncompressed text

From the same run, over 1 GiB of text. The regular expression is `"status":(404|503),"ms":[0-9]{3}\.`. The rare-literal times are so short that their ratios are rough.

| 16 files              | Rare literal | Frequent literal | Regular expression |
|-----------------------|--------------|------------------|--------------------|
| `rg`                  | 0.05         | 0.49             | 0.18               |
| `pl-grep --unordered` | 0.07         | 0.45             | 0.22               |
| `rg --sort path`      | 0.13         | 1.76             | 0.51               |
| `pl-grep`             | 0.08         | 0.46             | 0.24               |
| `pl-grep -j1`         | 0.16         | 0.90             | 0.56               |

| One file                          | Rare literal | Frequent literal | Regular expression |
|-----------------------------------|--------------|------------------|--------------------|
| `rg FILE`                         | 0.08         | 1.38             | 0.43               |
| `pl-grep FILE`                    | 0.07         | 0.43             | 0.23               |
| `cat FILE \| rg`                  | 0.45         | 1.42             | 0.56               |
| `cat FILE \| pl-grep`             | 0.42         | 0.79             | 0.60               |
| `cat FILE \| pl-grep --unordered` | 0.41         | 0.58             | 0.45               |

On 16 files, `pl-grep` is ahead when both tools keep file order. When neither does, `rg` is ahead on the rare literal and the regular expression, and `pl-grep` on the frequent literal. On one large file, `pl-grep` shares the file between lanes where `rg` uses one core.

`pl-stat` took 3.67 s on the one file with default lanes, and 9.94 s with `-j1`.

Not measured: data larger than memory, uncached reads, and directory trees larger than the one above. To run the uncompressed cases alone, use `python3 scripts/bench.py --plain-only`. To run single tables, use `--only`, as in `--only single.frequent`; `--list` prints their keys.

## More

- [Architecture](docs/ARCHITECTURE.md): how the three tools run
- [Decisions](docs/decisions.md): why they work that way
- [Plan](docs/plan.md) and [contributing](CONTRIBUTING.md)
