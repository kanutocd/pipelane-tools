# pipelane-grep

`pl-grep` is a parallel grep for many plain and gzip files, such as rotated logs. It searches several files at once and still prints matches in the order of the files.

```sh
pl-grep 'status=(500|502)' app.log*            # files in the order given
pl-grep --rotated ' 500 ' access.log*          # oldest first
pl-grep --unordered timeout app.log* | head    # lines as they are found
pl-grep -ic error app.log*                     # matches per file, ignoring case
```

Options: `-i`, `-F`, `-n`, `-c`, `-l`, `-m`, `-q`, `-h` and `-j`.

## Compared with zgrep

Patterns use [Rust `regex` syntax](https://docs.rs/regex/latest/regex/#syntax), which has no back-references. Binary files are printed like text, and a line longer than 64 MiB is skipped and reported.

## Speed

On 4 CPUs with 16 gzip files of equal size (1 GiB of text), searching for a rare string took 0.83 s, against 4.47 s for a `zgrep` loop. On uncompressed text, `ripgrep` is usually faster. See the [benchmarks](https://github.com/kanutocd/pipelane-tools#benchmarks) for the method and all results.

## Install

```sh
cargo install --locked pipelane-grep
```

Needs Rust 1.85 or later. Part of [pipelane-tools](https://github.com/kanutocd/pipelane-tools#readme), where all options and behavior are described.
