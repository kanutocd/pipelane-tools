# pipelane-stat

`pl-stat` summarizes lines or JSON Lines: count, sum, average, minimum, maximum and percentiles, by field.

```sh
cargo install --locked pipelane-stat
pl-stat 'count, p95(ms) by path' access.jsonl
```

Options and behavior are described in the [project README](https://github.com/kanutocd/pipelane-tools#readme).
