# pipelane-stat

[![Crates.io](https://img.shields.io/crates/v/pipelane-stat?label=pipelane-stat&logo=rust&logoColor=orange&color=B7410E)](https://crates.io/crates/pipelane-stat) [![MSRV](https://img.shields.io/crates/msrv/pipelane-stat?logo=rust&logoColor=orange&color=B7410E)](https://crates.io/crates/pipelane-stat) [![CI](https://img.shields.io/github/actions/workflow/status/kanutocd/pipelane-tools/ci.yml?logo=github&label=CI)](https://github.com/kanutocd/pipelane-tools/actions/workflows/ci.yml) [![GitHub License](https://img.shields.io/github/license/kanutocd/pipelane-tools?logoColor=white&logo=opensourceinitiative)](https://github.com/kanutocd/pipelane-tools/blob/main/LICENSE)

`pl-stat` summarizes log lines from plain and gzip files: count, sum, average, minimum, maximum and percentiles, by field.

```sh
pl-stat count access.jsonl
pl-stat 'count, avg(ms), p95(ms) by path' access.jsonl
pl-stat --json 'count by path' access.jsonl
```

`count` alone counts any lines. Fields need JSON Lines, and `a.b` reads nested objects.

With `-r`, `pl-stat` summarizes every text file under a directory: `pl-stat -r --include '*.jsonl' count logs/`.

## Usage

`pl-stat --help` prints:

```text
Usage: pl-stat [OPTIONS] EXPRESSION [FILE...]

Summarize the lines of plain and gzip files. With no FILE, or when FILE is -,
read standard input.

EXPRESSION is one quoted argument. Parts in [ ] are optional.

  AGGREGATE[, ...] [by FIELD[, ...]] [order by KEY [asc|desc]] [limit N]

  AGGREGATE   count, sum(f), avg(f), min(f), max(f), or p1(f) to p99(f)
  by          one row for each distinct value of the fields
  order by    sort on a KEY, which is an aggregate or a `by` field of this
              expression; ascending unless `desc`
  limit       print only the first N rows

Fields come from JSON Lines, and a.b reads a nested one. `count` alone counts
any lines. With --raw, the only field is `line`, the whole line: text after
`by`, and a number inside an aggregate.

Examples:
  pl-stat 'count' app.log
  pl-stat 'count, p95(ms) by path' requests.jsonl
  pl-stat 'count by path order by count desc limit 10' requests.jsonl
  pl-stat --raw 'count by line order by count desc' app.log
  pl-grep -o '[0-9]+$' app.log | pl-stat --raw 'count, p99(line)'

Options:
  -r, --recursive         read the files under directories; with no FILE, the current one
      --include GLOB      only read files whose name matches; may repeat
      --exclude GLOB      leave out files whose name matches; may repeat
      --exclude-dir GLOB  with -r, do not enter such directories; may repeat
      --raw               read lines as they are, in the field `line`
      --json              print JSON Lines instead of a tab-separated table
      --max-groups N      fail beyond this many groups (default: 10000)
  -j, --jobs NUM          lanes to read with (default: CPUs)
      --unordered         merge results as lanes finish
      --rotated           read rotated logs oldest first
      --help              print this help
      --version           print the version

Percentiles are within 1% of the nearest-rank value.
Exit status: 0 on success, 2 on error. Skipped lines are not an error.
```

## What to expect

- Percentiles are within 1% of the nearest-rank value.
- A line that is not JSON, or lacks a needed field, is left out and the number is reported. The exit status stays 0.
- More than 10,000 groups is an error unless `--max-groups` raises the limit.

## Speed

`pl-stat` reads several files at once, and shares a large plain file between lanes. See the [benchmarks](https://github.com/kanutocd/pipelane-tools#benchmarks) for the figures, the method and where other tools are faster.

## Install

```sh
cargo install --locked pipelane-stat
```

Needs Rust 1.85 or later. Part of [pipelane-tools](https://github.com/kanutocd/pipelane-tools#readme), where all options and behavior are described.
