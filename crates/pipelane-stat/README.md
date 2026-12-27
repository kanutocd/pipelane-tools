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

## What to expect

- Percentiles are within 1% of the nearest-rank value.
- A line that is not JSON, or lacks a needed field, is left out and the number is reported. The exit status stays 0.
- More than 10,000 groups is an error unless `--max-groups` raises the limit.

## Speed

On 4 CPUs with 16 gzip files of equal size (1 GiB of JSON log lines), `pl-stat` was **22× faster** than `zcat -f` piped to `angle-grinder` (4.26 s against 95.38 s). Only the counts per group were compared between the two. See the [benchmarks](https://github.com/kanutocd/pipelane-tools#benchmarks) for the method and all results.

## Install

```sh
cargo install --locked pipelane-stat
```

Needs Rust 1.85 or later. Part of [pipelane-tools](https://github.com/kanutocd/pipelane-tools#readme), where all options and behavior are described.
