# pipelane-grep

[![Crates.io](https://img.shields.io/crates/v/pipelane-grep?label=pipelane-grep&logo=rust&logoColor=orange&color=B7410E)](https://crates.io/crates/pipelane-grep) [![MSRV](https://img.shields.io/crates/msrv/pipelane-grep?logo=rust&logoColor=orange&color=B7410E)](https://crates.io/crates/pipelane-grep) [![CI](https://img.shields.io/github/actions/workflow/status/kanutocd/pipelane-tools/ci.yml?logo=github&label=CI)](https://github.com/kanutocd/pipelane-tools/actions/workflows/ci.yml) [![GitHub License](https://img.shields.io/github/license/kanutocd/pipelane-tools?logoColor=white&logo=opensourceinitiative)](https://github.com/kanutocd/pipelane-tools/blob/main/LICENSE)

`pl-grep` is a parallel grep for many plain and gzip files, such as rotated logs. It searches several files at once and still prints matches in the order of the files.

```sh
pl-grep 'status=(500|502)' app.log*            # files in the order given
pl-grep --rotated ' 500 ' access.log*          # oldest first
pl-grep --unordered timeout app.log* | head    # lines as they are found
pl-grep -ic error app.log*                     # matches per file, ignoring case
pl-grep -r error /var/log                      # every text file under a directory
```

Options: `-i`, `-F`, `-n`, `-c`, `-l`, `-m`, `-q`, `-h`, `-r` and `-j`.

## Compared with zgrep

Patterns use [Rust `regex` syntax](https://docs.rs/regex/latest/regex/#syntax), which has no back-references. Binary files are printed like text, and a line longer than 64 MiB is skipped and reported.

## Speed

On 4 CPUs with 16 gzip files of equal size (1 GiB of text), searching for a rare string was **6.4× faster** than a `zgrep` loop (0.78 s against 4.97 s). On one 4 GiB plain file, `pl-grep` was level with `ripgrep` for a rare string and about 2× faster for frequent matches and a regular expression. See the [benchmarks](https://github.com/kanutocd/pipelane-tools#benchmarks) for the method and all results.

## Install

```sh
cargo install --locked pipelane-grep
```

Needs Rust 1.85 or later. Part of [pipelane-tools](https://github.com/kanutocd/pipelane-tools#readme), where all options and behavior are described.
