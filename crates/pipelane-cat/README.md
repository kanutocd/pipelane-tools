# pipelane-cat

[![Crates.io](https://img.shields.io/crates/v/pipelane-cat?label=pipelane-cat&logo=rust&logoColor=orange&color=B7410E)](https://crates.io/crates/pipelane-cat) [![MSRV](https://img.shields.io/crates/msrv/pipelane-cat?logo=rust&logoColor=orange&color=B7410E)](https://crates.io/crates/pipelane-cat) [![CI](https://img.shields.io/github/actions/workflow/status/kanutocd/pipelane-tools/ci.yml?logo=github&label=CI)](https://github.com/kanutocd/pipelane-tools/actions/workflows/ci.yml) [![GitHub License](https://img.shields.io/github/license/kanutocd/pipelane-tools?logoColor=white&logo=opensourceinitiative)](https://github.com/kanutocd/pipelane-tools/blob/main/LICENSE)

`pl-cat` is `zcat -f` for many files at once: it decompresses them in parallel and prints them in the order given. Plain files pass through, and gzip is detected by content.

```sh
pl-cat app.log*                       # in the order given
pl-cat --rotated -n access.log*       # oldest first, numbered
pl-cat --unordered app.log* | head    # lines as they are read
```

With `-r`, `pl-cat` prints every file under a directory, in path order: `pl-cat -r logs/`.

## Usage

`pl-cat --help` prints:

```text
Usage: pl-cat [OPTIONS] [FILE...]

Print plain and gzip files, decompressed. With no FILE, or when FILE is -,
read standard input.

Files are decompressed in parallel and printed in the order given, unless
--unordered is given. Gzip is detected by content, not by name.

Examples:
  pl-cat app.log*
  pl-cat --rotated -n access.log*
  pl-cat -r --include '*.log*' logs/

Options:
  -r, --recursive         print the files under directories; with no FILE, the current one
      --include GLOB      only print files whose name matches; may repeat
      --exclude GLOB      leave out files whose name matches; may repeat
      --exclude-dir GLOB  with -r, do not enter such directories; may repeat
  -n                      number the output lines
  -j, --jobs NUM          lanes to read with (default: CPUs)
      --unordered         print lines as they are read
      --rotated           print rotated logs oldest first
      --buffer-mem N      memory for buffered output; K, M, G allowed (default: 64M)
      --spill-dir DIR     where output past that goes (default: temporary directory)
      --help              print this help
      --version           print the version

Exit status: 0 on success, 2 on error.
```

## Speed

On 4 CPUs with 16 gzip files of equal size (1 GiB of text), `pl-cat` was **4.6× faster** than `zcat -f` (1.08 s against 4.97 s), and 5.3× faster with `--unordered`. See the [benchmarks](https://github.com/kanutocd/pipelane-tools#benchmarks) for the method and all results.

## Install

```sh
cargo install --locked pipelane-cat
```

Needs Rust 1.85 or later. Part of [pipelane-tools](https://github.com/kanutocd/pipelane-tools#readme), where all options and behavior are described.
