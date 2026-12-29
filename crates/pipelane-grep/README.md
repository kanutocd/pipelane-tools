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

## Usage

`pl-grep --help` prints:

```text
Usage: pl-grep [OPTIONS] PATTERN [FILE...]

Search plain and gzip files for a regular expression (Rust `regex` syntax).
With no FILE, or when FILE is -, read standard input.

With -F, PATTERN is plain text.
Lines are printed in the order of the files unless --unordered is given.

Examples:
  pl-grep 'status=(500|502)' app.log*
  pl-grep -r -i error logs/
  pl-grep -ho '[0-9]+ms' app.log* | pl-stat --raw 'count by line'
  pl-grep --rotated -v healthcheck access.log*

Options:
  -r, --recursive         search directories; with no FILE, the current one
      --include GLOB      only search files whose name matches; may repeat
      --exclude GLOB      leave out files whose name matches; may repeat
      --exclude-dir GLOB  with -r, do not enter such directories; may repeat
  -i                      ignore case
  -v                      select the lines that do not match
  -F                      PATTERN is a fixed string, not a regular expression
  -n                      print line numbers
  -o                      print only the matches, each on its own line
  -A NUM                  also print NUM lines after each selected line
  -B NUM                  also print NUM lines before it
  -C NUM                  both; -A and -B override it
      --no-group-separator  no -- between groups of lines
  -c                      print the number of matching lines in each file
  -l                      print only the names of files with a match
  -m NUM                  stop each file after NUM matching lines
  -q                      print nothing; exit 0 at the first match
  -h                      do not print file names
  -j, --jobs NUM          lanes to search with (default: CPUs)
      --unordered         print lines as they are found
      --rotated           search rotated logs oldest first
      --buffer-mem N      memory for buffered output; K, M, G allowed (default: 64M)
      --spill-dir DIR     where output past that goes (default: temporary directory)
      --help              print this help
      --version           print the version

Exit status: 0 if a line was selected, 1 if none did, 2 on error.
With -q, a match exits 0 even after an error.
```

## Compared with zgrep

Patterns use [Rust `regex` syntax](https://docs.rs/regex/latest/regex/#syntax), which has no back-references. With `-o`, the first of overlapping alternatives wins, not the longest. Binary files are printed like text, and a line longer than 64 MiB is skipped and reported.

## Speed

`pl-grep` searches several files at once, and shares a large plain file between lanes. See the [benchmarks](https://github.com/kanutocd/pipelane-tools#benchmarks) for the figures, the method and where other tools are faster.

## Install

```sh
cargo install --locked pipelane-grep
```

Needs Rust 1.85 or later. Part of [pipelane-tools](https://github.com/kanutocd/pipelane-tools#readme), where all options and behavior are described.
