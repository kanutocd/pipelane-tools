# pipelane-cat

`pl-cat` is `zcat -f` for many files at once: it decompresses them in parallel and prints them in the order given. Plain files pass through, and gzip is detected by content.

```sh
pl-cat app.log*                       # in the order given
pl-cat --rotated -n access.log*       # oldest first, numbered
pl-cat --unordered app.log* | head    # lines as they are read
```

## Speed

On 4 CPUs with 16 gzip files of equal size (1 GiB of text), `pl-cat` took 1.29 s, or 0.77 s with `--unordered`, against 4.58 s for `zcat -f`. See the [benchmarks](https://github.com/kanutocd/pipelane-tools#benchmarks) for the method and all results.

## Install

```sh
cargo install --locked pipelane-cat
```

Needs Rust 1.85 or later. Part of [pipelane-tools](https://github.com/kanutocd/pipelane-tools#readme), where all options and behavior are described.
