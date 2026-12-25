# pipelane-stat

`pl-stat` summarizes log lines from plain and gzip files: count, sum, average, minimum, maximum and percentiles, by field.

```sh
pl-stat count access.jsonl
pl-stat 'count, avg(ms), p95(ms) by path' access.jsonl
pl-stat --json 'count by path' access.jsonl
```

`count` alone counts any lines. Fields need JSON Lines, and `a.b` reads nested objects.

## What to expect

- Percentiles are within 1% of the nearest-rank value.
- A line that is not JSON, or lacks a needed field, is left out and the number is reported. The exit status stays 0.
- More than 10,000 groups is an error unless `--max-groups` raises the limit.

See the [benchmarks](https://github.com/kanutocd/pipelane-tools#benchmarks) for timings.

## Install

```sh
cargo install --locked pipelane-stat
```

Needs Rust 1.85 or later. Part of [pipelane-tools](https://github.com/kanutocd/pipelane-tools#readme), where all options and behavior are described.
