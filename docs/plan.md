# pipelane-tools plan

Locked 23 December 2026. Change it only with a dated entry in `decisions.md`.

## Goal

A small family of Unix-style tools for text streams and many files, starting with logs, that show what pipelane is for. It grows out of the admiration for Unix pipelines that inspired pipelane itself.

**OS pipes between tools, pipelane inside each tool.** Every binary does one job, reads files or stdin, writes stdout and sends errors to stderr.

```sh
pl-grep --rotated ' 500 ' access.log* | pl-stat count
pl-cat access.log* | awk '{print $1}' | sort | uniq -c
pl-grep --unordered timeout app.log* | head
```

## What fits

The work must split into independent pieces that are worth running in parallel.

| Source                                         | Fit                                              |
|------------------------------------------------|--------------------------------------------------|
| Logs, JSON Lines, database dumps, source trees | Good, especially across many files               |
| stdin from another program                     | Works, with lanes processing batches of lines    |
| Slow I/O, such as URLs or object storage       | Good in principle; needs a new source, not in v1 |
| One huge gzip file                             | Weak: decompression stays on one core            |
| Very small work per item                       | Weak: handoffs can cost more than the work       |

v1 reads lines. CSV is not supported as records, because a quoted field can span lines.

## Workspace

```text
pipelane-tools/
  crates/pipelane-tools-core   # library: file sources, records, gzip, output, exit handling
  crates/pipelane-cat    # binary pl-cat
  crates/pipelane-grep   # binary pl-grep
  crates/pipelane-stat   # binary pl-stat
```

The binaries depend on `pipelane = "0.5"`. The MSRV is 1.85. The four `pipelane-*` crate names were free on crates.io on 23 December 2026. Binary names have not been checked against distro packages.

## The tools

| Binary    | Job                                                    | v1 options                                                   |
|-----------|--------------------------------------------------------|--------------------------------------------------------------|
| `pl-cat`  | Decompress many files in parallel and emit their lines | `-n`                                                         |
| `pl-grep` | Search plain and gzip files                            | `-i`, `-F`, `-n`, `-c`, `-l`, `-m NUM`, `-q`, `-h`           |
| `pl-stat` | Summarize lines or JSON Lines                          | `count`, `sum`, `avg`, `min`, `max`, percentiles, `by FIELD` |

Shared by all three: `--unordered`, `--rotated`, `-j NUM`.

A new binary needs a reason to exist: parallel work that coreutils and common tools don't already do well.

## Ordered and unordered

Every tool offers both. Ordered is the default.

| Mode          | Output                                         | Stages                  | Trade-off                |
|---------------|------------------------------------------------|-------------------------|--------------------------|
| Ordered       | Same bytes every run, files in the order given | `*_ordered_n`           | Buffering, or lanes wait |
| `--unordered` | Lines arrive as they are ready                 | `pipe_n`, `flat_pipe_n` | Files interleave         |

- Chunks always end on a line boundary, so interleaving never splits a line.
- `pl-grep --unordered` prefixes file names whenever it searches several files.
- Input order is separate: files are read as given, and `--rotated` sorts them oldest first by rotation age.
- For `pl-stat`, ordering affects only the last digits of floating-point sums.

### Keeping ordered mode parallel

Streaming chunks through `flat_pipe_ordered_n` does not stay parallel when files produce much output. A lane that is not next in line stops after about two chunks. In a test with four lanes, three later files produced 6 of 300 chunks while the first was slow.

Proposal: in ordered mode, each lane finishes its whole file into a buffer and returns it through `pipe_ordered_n`. Past a memory limit, the buffer spills to a temporary file.

- Gain: up to `-j` files are processed at once.
- Cost: nothing prints until the first file is done, and large outputs use disk.
- Alternative: make reply buffering configurable in pipelane. This changes the library, and more buffering alone still needs a memory bound.

Phase 0 decides between these with measurements.

## pipelane-tools-core

- File sources keep the given order. Rotation sorting is an option: `.10.gz`, `.2.gz`, `.1`, then the live file, and dated files by date.
- Records are lines in v1.
- Reading: gzip detected by magic bytes, decoded with `flate2`'s `MultiGzDecoder`.
- Line-aligned chunks of about 64 KiB, with a cap for very long lines.
- File errors reported as data, so one bad file does not stop the run.
- Broken pipe, stop flag and exit status handling.

Extract it from real code. Add an API only when a second binary needs it.

## Unix behavior

| Topic                      | Rule                                                                                                       |
|----------------------------|------------------------------------------------------------------------------------------------------------|
| Exit status                | 0 success, 2 error. `pl-grep` also returns 1 for no match, and 0 for `-q` with a match even after an error |
| Broken pipe                | Stop quietly                                                                                               |
| Matching                   | `regex::bytes`. Its syntax differs from `grep`; document it                                                |
| Live stdin                 | Use a batch size of 1 and flush, so lines are not held back                                                |
| Quiet stdin                | pipelane cannot cancel a source blocked in a read. After an early stop, flush and exit the process         |
| Non-JSON line in `pl-stat` | Skip it and report the number skipped                                                                      |

## pl-stat notes

Syntax: one quoted expression, then the files.

```sh
pl-stat count access.jsonl
pl-stat 'count, avg(ms), p95(ms) by path' access.jsonl
pl-grep -h '"status":500' *.jsonl | pl-stat 'count by path'
```

```text
expression = aggregate {"," aggregate} ["by" field {"," field}]
             ["order" "by" key ["asc" | "desc"]] ["limit" N]
key        = aggregate | field
aggregate  = "count" | function "(" field ")"
function   = "sum" | "avg" | "min" | "max" | "pNN"
```

- No filtering in the expression. Use `pl-grep`.
- `order by` (0.6) takes an aggregate or group field that appears in the expression, `asc` by default. Ties keep the group order.
- `limit N` (0.6) has no default. Without `order by` it keeps the first N rows in group order. `--max-groups` still counts every group.
- `--raw` (0.6) reads each line as text in the field `line`, without its `\n` or `\r\n`. No other field is allowed, and `line` is not a number.
- Output is tab-separated with a header row, or JSON Lines with `--json`.
- `count` alone counts any lines. Without `--raw`, fields need JSON Lines, and a dot reaches into nested objects (`http.status`).
- A record missing a needed field, or holding a non-number where a number is needed, is skipped and reported.
- Use `pl-grep -h` (no file names) when piping JSON from several files.

With file arguments, each lane summarizes one file and `try_reduce` merges the summaries. From stdin, lanes summarize batches of lines. Percentiles need a mergeable sketch with a stated error bound. Group cardinality needs a limit.

## Status

- [X] Phase 0: spike
- [X] Phase 1: `pl-grep` core
- [X] Phase 2: `pl-grep` options
- [X] Phase 3: `pl-cat`
- [X] Phase 4: `pl-stat`
- [X] Phase 5: release
- [X] Phase 6: prebuilt binaries
- [X] Phase 7: `pl-grep` matching loop
- [X] Phase 8: segments, and `pl-stat` on large files
- [X] Phase 9: `pl-grep` on large files, then release 0.2
- [X] Phase 10: directory walk, and `pl-grep -r`
- [X] Phase 11: `-r` for `pl-cat` and `pl-stat`, then release 0.3
- [X] Phase 12: less work for each file
- [X] Phase 13: batch small files, then release 0.4
- [X] Phase 14: name filters on every file, then release 0.5
- [X] Phase 15: examples on public data
- [X] Phase 16: `pl-grep -v`
- [X] Phase 17: `pl-grep -o`, and `pl-stat --raw`
- [X] Phase 18: `order by` and `limit`, then release 0.6
- [X] Phase 19: context lines, then release 0.7
- [ ] Phase 20: numbers from `line` with `--raw`
- [ ] Phase 21: showcases on large data, then release 0.7.1
- [ ] Phase 22: the plain-search slowdown, time-boxed

## Phases

| Phase                | Delivers                                       | Done when                                                                                    |
|----------------------|------------------------------------------------|----------------------------------------------------------------------------------------------|
| 0. Spike             | Ordered and unordered reading of `.gz` files   | Time and memory for even and skewed sets; ordered design chosen                              |
| 1. `pl-grep` core    | Search, rotation sort, both modes              | Ordered output matches `zgrep -E` over files in the same order; unordered has the same lines |
| 2. `pl-grep` options | v1 options and exit statuses                   | Comparison tests on syntax both tools share                                                  |
| 3. `pl-cat`          | Second binary; extract `pipelane-tools-core`   | Ordered output matches `zcat -f` over files in the same order                                |
| 4. `pl-stat`         | Aggregation from files and stdin               | Results match a serial pass; percentiles within bound                                        |
| 5. Release           | Hardening, docs, benchmarks, CI                | Library published first, then the binaries                                                   |
| 6. Binaries          | Release archives, Homebrew tap, Scoop bucket   | A `v*` tag drafts a release; each tool installs from it and runs                             |
| 7. Matching loop     | `pl-grep` searches blocks, not single lines    | Same output as line-by-line matching; single-lane time measured before and after             |
| 8. Segments          | Splitting in core; `pl-stat` uses it           | Same results as 0.1; one large plain file gets faster with more lanes                        |
| 9. 0.2               | `pl-grep` uses segments; release               | Same output and exit status as unsplit; benchmarks published                                 |
| 10. Directory walk   | Walk in core; `pl-grep -r`                     | Same lines as `grep -r` on text files; stable order; time to first output measured           |
| 11. 0.3              | `-r` for `pl-cat` and `pl-stat`, `--include`   | Same results as naming the walked files; released                                            |
| 12. Per-file cost    | Fewer reads, copies and lookups for each file  | Same output; each change timed alone on the small-files set                                  |
| 13. Batching and 0.4 | Lanes take small files in groups; release      | Same output and exit status; benchmarks published; released                                  |
| 14. Filters and 0.5  | `--include`, `--exclude`, `--exclude-dir`      | Same files read as `grep` with the same filters; released                                    |
| 15. Examples         | GH Archive and SSH showcases under `examples/` | Scripts run from a clean checkout; CI runs them on synthetic fixtures; no datasets committed |
| 16. Invert           | `pl-grep -v`                                   | Same output and exit status as `zgrep -v`, also with `-c`, `-l`, `-m`, `-n` and `-q`         |
| 17. Only matching    | `pl-grep -o`; `pl-stat --raw`                  | `-o` matches `zgrep -o`; the SSH example needs no `sed`                                      |
| 18. Top N and 0.6    | `order by`, `limit`; release                   | Results match a serial pass; "top 10" is one command; examples use the released binaries     |
| 19. Context and 0.7  | `-A`, `-B`, `-C`, `--no-group-separator`       | Same output as GNU `grep` on decompressed copies; released                                   |
| 20. Numeric lines    | Aggregates on `line` with `--raw`             | All aggregates work on `pl-grep -o` output; same results as a serial pass                    |
| 21. Showcases, 0.7.1 | Sized `fetch.sh`, richer READMEs; release     | Large data is one argument away; commands and output are in each README and checked          |
| 22. Slowdown         | At most two attempts                          | Passes the limit below, or stays documented as known                                         |

Hardening tests cover corrupt gzip, unreadable files, long lines, invalid UTF-8, `head`, and quiet stdin.

## Prebuilt binaries

`release.yml` runs on a `v*` tag, checks it against the workspace version, and builds Linux (x86_64 and arm64), macOS (Intel and Apple silicon) and Windows (x86_64). Each target has one archive with all three tools, `pipelane-tools-v<version>-<target>.tar.gz`, or `.zip` on Windows, holding a directory of the same name. The `binstall` metadata in each binary crate depends on these names. Checksums and build attestations are added, and the release stays a draft until published by hand. Before choosing static `musl` builds for Linux, benchmark them against `gnu`.

## 0.2: large plain files

0.1 is built for piles of logs. 0.2 is for one huge plain file too, which 0.1 reads on one core. Profile before each change.

**Matching loop.** `pl-grep` searches a whole block, finds the line around each hit and matches that line again on its own, which covers matches that would cross lines. Patterns for which this is not safe, such as ones with `\A`, `\z` or `(?-m)`, are matched line by line as before. Differential tests compare the two.

**Segments.** `pipelane-tools-core` cuts a plain regular file into ranges that end on a newline and gives a reader for each. Gzip files, stdin and pipes stay whole.

- The segment size is fixed and does not depend on `-j`, so ordered output is the same for any number of lanes.
- A line belongs to the segment it starts in. The last segment reads to the end of the file.
- `pl-stat` summarizes segments and merges them. Counts, `min`, `max` and percentiles match 0.1 exactly. `sum` and `avg` can differ from 0.1 in the last digits, and are compared within a relative 1e-11.
- `pl-grep` writes segments in order. `-c` and `-l` combine them per file, `-q` stops at the first match, and `-m` does not split. How `-n` numbers lines across segments is decided in Phase 9.
- `pl-cat` does not use segments: it has no per-line work to share out, and one writer passes every byte.

**Benchmarks.** Measure at tens of GiB on 4 or more CPUs, with `-j 1` against the default. Report data that fits in memory separately from data that does not, and cached runs separately from uncached. A standard GitHub runner may lack the disk for this. 0.2.0 is released on 4 GiB results instead; this measurement is left to a later minor version (see `docs/decisions.md`).

**Not in 0.2.** One gzip stream is still decompressed on one core. Whether to move matching or parsing of a single gzip file to other lanes is decided from the profiles.

## 0.3: directory walk

With `-r`, the tools search whole log trees without `find` or `xargs`. The walk lives in `pipelane-tools-core` and behaves the same in all three. Without `-r`, nothing changes.

**The walk.** A directory argument gives every regular file under it, hidden ones included. Symlinks met during the walk are not followed. A directory or file that cannot be read is reported, the run goes on, and the exit status is 2.

**Order.** Files are sorted by path, so output is the same from run to run. A rotation family stays together, and `--rotated` puts it oldest first. The first version finishes the walk before reading any file. Measure the time to first output on a large tree before deciding whether the walk has to feed the search as it goes.

**Binary files.** `pl-grep` and `pl-stat` skip binary files found by the walk, judged by a NUL byte near the start, after decompression. `pl-cat` copies them, since it passes bytes on unchanged. A file named on the command line is handled as before.

**`--include GLOB`.** Keeps only walked files whose name matches. It can be given more than once. It helps `pl-stat`, which would otherwise merge unrelated logs into one summary.

**Dependencies.** `walkdir` or `ignore`, chosen in Phase 10 under the dependency rules.

**Not in 0.3.** `.gitignore` rules, hidden-file rules and file type filters. `rg` does those well for source trees.

**Open, decided in Phase 10:** whether `-r` with no file argument searches the current directory, as `grep -r` does, or reads stdin.

## 0.4: many small files

With tens of thousands of small files, the time goes on work done once per file and on handing results over one file at a time. In the 0.3.0 `Bench` run, `pl-grep -r` took 0.32 s on 20,000 files and `grep -r` 0.07 s. `grep -r` is the yardstick. Profile before each change, time each change alone, and drop one that does not help.

**Per file (Phase 12).** Candidates, from profiling one CPU:

- Read the start of a file once, for both the gzip check and the binary check, instead of two single-byte reads followed by another.
- Reuse one read buffer in each lane, instead of growing and zero-filling a new one for each file.
- Keep what the walk learns about a file, so that splitting does not look it up again.

**Batching (Phase 13).** A lane takes a group of small files and hands their results over together. Ordered output, error messages, counts, `-l`, `-q`, `-m` and stdin behave as before. A large or live input is never held back to fill a group. The group size is fixed by measurement and does not depend on `-j`.

**Parallel walk.** Not planned. The walk is a small part of a cached run. Measure an uncached tree and a network disk first; a parallel walk would also have to keep the order stable.

**Measure** on 4 or more CPUs as well as one, with `-j 1` against the default, cached and uncached, and report first output as well as the total.

## 0.5: name filters

`--include` in 0.3 narrows only what a walk finds. The shell builds many file lists too, as in `pl-grep error app.log*`, so in 0.5 the filters apply to every file. All three tools behave the same.

**`--include GLOB` and `--exclude GLOB`.** A file is read if it matches some `--include`, or none was given, and matches no `--exclude`. Both may be repeated, and neither needs `-r`.

- They apply to files named as arguments and to files a walk finds. Stdin is never filtered.
- A glob matches the file name, not the path.
- A named file that is filtered out is skipped without a message, even if it does not exist.
- If nothing is left, nothing is read. Stdin does not take its place.
- File name prefixes follow the arguments given, not the files left, so the output format does not depend on what matched.

**`--exclude-dir GLOB`.** The walk does not enter a directory whose name matches, including one named on the command line. The current directory is never excluded. It needs `-r`, and may be repeated.

**Unlike `grep`,** `--exclude` wins over `--include` whatever their order.

**Not in 0.5.** Globs on paths, ignore files and file type filters.

## 0.6: investigations on public data

The examples come first, and what is awkward in them drives the rest.

**Invert.** Inverted output must be the same across block and lane boundaries. Test it against line-by-line matching first, and benchmark it, since `-v` often prints most of the input.

**Only matching.** `-o` prints each non-empty match on its own line. `-c` still counts lines, and `-v -o` prints no text. With several files, piping into `pl-stat --raw` needs `-h`.

## 0.7: context lines

`--` separates groups that are not adjacent, including across files, with or without `-h`, as GNU `grep` does. `--no-group-separator` removes it. The first version reads on one lane when context is asked for, as `-n` does. With `--unordered`, a context group is never split.

## 0.7.1: numbers from raw lines, and showcases

**Numeric lines.** With `--raw`, `line` stays text after `by` and is read as a number inside an aggregate. Spaces around it are ignored. A line that is not a finite number is skipped and counted, as with JSON, so in `count, avg(line)` the count covers only numbers. `-o` has no capture groups, so a number after a key takes two passes:

```sh
pl-grep -o 'ms=[0-9]+' app.log | pl-grep -o '[0-9]+$' | pl-stat --raw 'p99(line)'
```

**Showcases.** Anyone who wants to try the tools on a lot of data can fetch it.

- Each `fetch.sh` takes an optional size argument. The default stays small. It says roughly how much it will download before it starts.
- GH Archive takes a range of days, and is the way to very large data. NASA takes `jul`, `aug` or both, which is all there is. OpenSSH takes `full` for Loghub's complete log.
- Each README shows the commands and their real output, and names the data the output came from. A check compares the commands with `run.sh`.
- Lead with composability (`pl-cat`, `pl-grep`, `pl-stat` and ordinary Unix tools in one pipe) and with expressions such as `count, p50(bytes), p95(bytes), p99(bytes), max(bytes) by type order by count desc limit 6`.
- No timings in the example READMEs. Speed figures stay in the main README.
- A range of days is checked for the fields the queries need, and large group counts set `--max-groups`.

**Slowdown.** Searches of plain files with frequent matches are slower than in 0.5.0. The first attempt moves the `-v` and `-o` matcher into `pipelane-tools-core`, on its own branch. It is kept only if two `Bench` runs both show the `-j1` frequent-match rows at least 3% faster than 0.7.0, with no other row worse. It never holds up 0.7.1.

## Benchmarks

Compare `pl-grep` with a `zgrep` loop and `rg -z`, `pl-cat` with `zcat`, and `pl-stat` with `angle-grinder`. Give compared tools the same file order. Use many similar files, one huge oldest file among small ones, and rare and frequent matches. Run both modes, and `-j 1` against the default.

## Not planned

Live tailing with timestamp merging, SQL queries, clones of coreutils. `lnav` already covers the first two.
