# Decisions

Newest last. Add an entry for any change to `plan.md`.

## 2026-12-23: plan locked

- Crates are prefixed `pipelane-`, binaries `pl-`. The library is `pipelane-tools-core`.
- Tools are ordered by default and take `--unordered`.
- Files are read in the given order; `--rotated` sorts by rotation age.
- `pl-stat` takes one expression: aggregates, then an optional `by`.
- MSRV 1.85. Crates stay `publish = false` until Phase 5.

## 2026-12-23: ordered mode buffers each file and spills (provisional)

Ordered mode returns each file's output from `pipe_ordered_n` as one buffer, not as chunks through `flat_pipe_ordered_n`.

- All buffers share one memory budget; past it, a buffer spills to an unlinked temporary file. A per-file limit would not bound memory, because lanes can finish about 64 files ahead of the one being written.
- `--unordered` stays on `flat_pipe_n`.
- pipelane is not changed.

Measured with `python3 spikes/phase0/run.py --size-mb 256 --runs 3 -j 4 --mem-mb 64` on a **1-CPU** Linux sandbox. 16 files, every output checked against `gzip -dc | grep -F`. Heavy output, where the strategies differ:

| Set             | Strategy  | First output s | Total s | Peak RSS MiB | Spill MiB | Overlap MiB |
|-----------------|-----------|----------------|---------|--------------|-----------|-------------|
| even            | stream    | 0.005          | 0.86    | 11           | 0         | 0.7         |
| even            | buffer    | 0.212          | 0.93    | 68           | 29        | 45.4        |
| even            | unordered | 0.015          | 0.86    | 16           | 0         | 44.3        |
| skew, big first | stream    | 0.006          | 0.83    | 11           | 0         | 0.7         |
| skew, big first | buffer    | 0.507          | 0.96    | 69           | 130       | 25.6        |
| skew, big first | unordered | 0.017          | 0.90    | 17           | 0         | 128.0       |
| skew, big last  | stream    | 0.005          | 0.85    | 10           | 0         | 0.7         |
| skew, big last  | buffer    | 0.115          | 0.96    | 87           | 64        | 24.1        |
| skew, big last  | unordered | 0.017          | 0.86    | 13           | 0         | 23.4        |

"Overlap" is output that later files produced before the first file finished.

- One CPU cannot show a parallel speedup, so these totals do not compare speed. The choice rests on overlap: streaming left the later lanes almost idle, as the pipelane source predicts.
- Light output (about 1% of lines) did not separate the strategies at this size.

Costs accepted:

- Nothing prints until the first file is done.
- Spill can approach the whole output, so disk use is not bounded. The temporary directory may be RAM-backed (`tmpfs`).
- A closed pipe is noticed only when writing, so the real tool needs a stop flag checked inside each file.

**Confirm on a multi-core machine** with the default run. Keep this decision if `buffer` is clearly faster than `stream` on heavy output (say 1.5 times or more with 4 lanes). Otherwise use `flat_pipe_ordered_n`, which is simpler and needs no disk.

Not measured: letting the lane whose turn it is write directly while the others buffer. It could remove the first-output delay; try it if that delay matters.

## 2026-12-24: ordered mode confirmed on 4 CPUs; unordered mismatch open

`python3 spikes/phase0/run.py` with its defaults (Linux x86_64, 4 CPUs, `-j 4`, 1024 MiB per set, median of 5). Total seconds:

| Set             | Output | stream | buffer | unordered | stream -j1 |
|-----------------|--------|--------|--------|-----------|------------|
| even            | light  | 3.08   | 1.24   | 1.29      | 3.43       |
| even            | heavy  | 4.41   | 1.98   | 1.36      | 4.08       |
| skew, big first | light  | 3.08   | 2.17   | 1.93      | 3.44       |

- The 2026-12-23 choice stands: `buffer` was 2.2 times as fast as `stream` on even, heavy output (2.5 times on light). Streaming with 4 lanes was no faster than one lane on heavy output.
- Light output does separate the strategies at this size.
- Costs measured: first output at 1.73 s with a 512 MiB first file (streaming: 0.026 s); 340 MiB spilled and 71 MiB peak memory on even, heavy.

**Open:** the run then stopped because `unordered` output differed from `gzip -dc | grep -F` on skew, big first (presumably heavy output). Not reproduced on 1 CPU, and reading the spike and pipelane's unordered stage showed no cause. Heavy rows for that set and all of skew, big last are missing. Do not build `--unordered` until this is explained. `run.py` now keeps the wrong output in `target/work/failed/` and carries on; `--verify-only N` repeats the check without timing.

## 2026-12-24: phase 0 result, with all sets measured

Second full run with the same machine and defaults. It supplies the rows missing from the entry above. Total seconds (first output seconds):

| Set             | Output | stream       | buffer       | unordered    | Buffer spill MiB |
|-----------------|--------|--------------|--------------|--------------|------------------|
| even            | light  | 2.99 (0.021) | 1.20 (0.238) | 1.06 (0.022) | 0                |
| even            | heavy  | 4.26 (0.004) | 2.06 (0.323) | 1.47 (0.004) | 336              |
| skew, big first | light  | 2.86 (0.023) | 2.24 (1.735) | 1.78 (0.022) | 0                |
| skew, big first | heavy  | 4.07 (0.003) | 3.48 (2.322) | 2.16 (0.004) | 960              |
| skew, big last  | light  | 3.05 (0.027) | 2.32 (0.124) | 2.33 (0.021) | 0                |
| skew, big last  | heavy  | 4.28 (0.003) | 3.25 (0.162) | 2.77 (0.003) | 501              |

**Decision: ordered mode buffers and spills.** It had the lower total time than `stream` in all six cases. Peak memory stayed at 72 MiB or less.

- On heavy output it was 2.1 times as fast as `stream` on the even set, but only 1.2 (big first) and 1.3 (big last) times on the skewed sets. The 1.5 bar set on 2026-12-23 is met on the even set only.
- The worst case is a big first file with heavy output: 2.3 s before any output and 960 MiB spilled out of 1024 MiB.
- Next to try, before `pl-grep` depends on this: the lane whose turn it is writes directly while the others buffer. It is expected to remove most of that delay and spill, but it is not measured.

**Unordered mismatch:** still unexplained. `--verify-only 20` passed all 60 checks, and a second full run followed. This no longer blocks `--unordered`, but its tests must compare output with `grep` over repeated runs.

## 2026-12-24: `direct` variant added to the spike, not yet adopted

`direct` is `buffer`, except that the file next in line writes straight to stdout. On the 1-CPU sandbox, 1024 MiB per set, `-j 4`, 64 MiB budget, median of 3, heavy output:

| Set             | Strategy | First output s | Total s | Peak RSS MiB | Spill MiB |
|-----------------|----------|----------------|---------|--------------|-----------|
| skew, big first | buffer   | 2.96           | 5.36    | 76           | 748       |
| skew, big first | direct   | 0.01           | 4.66    | 93           | 101       |
| even            | buffer   | 1.31           | 6.08    | 79           | 236       |
| even            | direct   | 0.01           | 5.66    | 115          | 120       |

Totals on one CPU say nothing about parallel speedup.

Adopt `direct` if the 4-CPU run shows, on heavy output, first output under 0.1 s on every set and total time no more than 5% above `buffer`. Its peak memory was higher than `buffer` here; the cause is not known.

## 2026-12-24: ordered mode uses `direct`

Each file buffers and spills, and the file next in line writes straight to stdout. On 4 CPUs with heavy output, `direct` had first output under 0.1 s on every set and lower total time than `buffer`.

The 64 MiB budget limits buffered output, not process memory (105 MiB peak measured).

The earlier `unordered` mismatches no longer block `--unordered`. The two saved failures were single-bit flips in the `grep` reference files, on a machine with a known memory defect.
## 2026-12-24: `pl-grep` core choices

- Two options beyond the plan's list, both needed to test and control spilling: `--spill-dir DIR` (default: the temporary directory) and `--buffer-mem SIZE` (default 64M).
- Spill files come from the `tempfile` crate: unlinked on Unix, delete-on-close on Windows.
- A line over 64 MiB is skipped and reported. The spike split long lines at 1 MiB, which changes what matches and adds newlines.
- What was read from a file before an error is searched and printed. The spike dropped that file's buffer.
- Binary input is treated as text.
- `--rotated` groups rotations of one log. Groups keep the order in which they first appear.
- Only the first `-` reads stdin.
- A closed pipe sets a stop flag checked before every read. A read that is already blocked cannot be cancelled, so with stdin among the inputs the process exits.
- Exit status is 0 or 2. Status 1 comes with the other exit statuses in Phase 2.

**Correction to the 2026-12-23 entry on ordered mode.** Lanes cannot finish about 64 files ahead. In pipelane 0.5.0 a lane that returns a result out of turn waits for its turn, so only `-j` minus 1 later files finish while the first is being searched (checked with `-j 4`: files 1 to 3 finished, and no other until file 0 did). The 64-batch lead applies only to batches with no output. The shared memory budget still holds. It also means a big first file leaves the other lanes idle after one file each, which fits the small gain on the "skew, big first" set. Not changed here.

**Open for Phase 5:** zero padding after a gzip stream is reported as an error.

## 2026-12-24: `pl-grep` options and exit statuses

- Where `grep` and the `zgrep` script differ, `pl-grep` follows `grep`: `-q` with a match exits 0 after an error, a file that cannot be opened gets no `-c` count, `-l` names stdin `(standard input)`, and `-ql` prints nothing.
- `-q` searches in any order, so it can exit at the first match found.
- With `-m`, `-l` or `-q`, stdin is read by one lane, so it is not read past the answer.

## 2026-12-24: `-m0` and `-lc` follow GNU `grep`

BSD `grep` on macOS prints every line under `-m0`, `-cm0` and `-lm0`, and exits 1. `pl-grep` prints nothing and exits 1, as GNU `grep` does. The `zgrep` comparison test expects no output for these options instead of the local tool's.

Under `-lc`, BSD `grep` prints a count before each name. `pl-grep` prints only the name, so the test asks the local tool for `-l` alone.

## 2026-12-24: `pl-cat` behavior

- Ordered output matches `gzip -cdf` byte for byte, so lines can join across files. `--unordered` with several files adds the missing newline, so that lines from different files never merge.
- `-n` numbers the output as `cat -n` would, across files.
- A line over 64 MiB is copied in pieces. With `--unordered` and several files it is skipped and reported, because pieces would mix with other files' lines.
- The BSD `gzip -cdf` on macOS drops files of 1 to 3 bytes. `pl-cat` prints them, and the comparison test leaves them out.

## 2026-12-24: `pl-stat` design

### Percentiles: a log-bucket sketch, written in `pipelane-stat`

- DDSketch's method: a value `v > 0` is counted in bucket `ceil(ln v / ln g)`, where `g = (1 + a) / (1 - a)`. Negative values use a second set of buckets, and zero has its own count.
- **Promise:** `pNN` is within 1% (`a = 0.01`) of the exact nearest-rank value, the value at position `ceil(NN / 100 * count)` of the sorted values. `NN` is a whole number from 1 to 99.
- Merging adds bucket counts, so percentiles do not depend on how lines were split between lanes.
- Written here because it is small and the bound, negative values included, is ours to test. `sketches-ddsketch` is the alternative. t-digest has no fixed error bound and its result depends on merge order.

### Groups: at most 10,000 by default

- `--max-groups N` changes the limit. Passing it is an error: a message, exit 2, and no table.
- No "other" row and no partial table: which groups made it in would depend on lane timing.
- Estimate, not measured: one percentile field takes a few KiB per group, so tens of MiB per lane at the limit. Each lane holds its own map until the merge.

### JSON: `serde_json`

- A direct dependency of `pipelane-stat` only. 1.0.157 (2026-12-07) builds on Rust 1.85, and it and the crates it locks were published at least 14 days ago.
- Each line is parsed to `serde_json::Value`. Parse only the needed fields if the benchmarks show parsing dominates.

### Results

- `count`, `min`, `max` and percentiles are identical to a serial pass. `sum` and `avg` use compensated summation and are tested to a relative difference of 1e-12, because floating-point addition depends on order.
- Numbers are read as 64-bit floats, so integers above 2^53 lose precision.
- Rows are sorted by group key, in both modes.
- A `by` value may be a string, number, boolean or null. A line is skipped whole, for every aggregate, if it is not JSON, lacks a needed field, or has the wrong type in one. The number skipped goes to stderr and the exit status stays 0.

## 2026-12-25: `pl-stat` choices made while building it

- Group columns come first, then the aggregates as written. A name listed twice is an error.
- An aggregate with no values is `null` in both formats, except `count` and `sum`, which are 0. In the table a null group key also prints `null`.
- Tabs, newlines, carriage returns and backslashes in a key are escaped in the table.
- A percentile is clamped to the smallest and largest value seen, which can only bring it closer.
- Sums use Neumaier's method. Ordered mode merges in input order, so it repeats for files; from live stdin the blocks can split differently, and the last digit of a sum could differ.
- Passing `--max-groups` exits the process at once, since stdin may be blocked in a read.

## 2026-12-25: release preparation

- Zero padding after a gzip stream is ignored. Other trailing data is an error, where `gzip -cdf` copies it through; this is the one case where `pl-cat` is known to differ from it on a gzip file with a readable stream.
- A Windows console shows bytes that are not UTF-8 as U+FFFD, instead of failing.
- All four crates are publishable. The names were still free on crates.io, and no Ubuntu 24.04 package ships `pl-cat`, `pl-grep` or `pl-stat`.
- Publishing is done by hand, following `RELEASING.md`. No publishing token is in CI.
- Benchmarks run from the `Bench` workflow or `scripts/bench.py`. None are published yet: the development sandbox has one CPU.

## 2026-12-25: prebuilt binaries are Phase 6; wildcards and `binstall` metadata come first

- Phase 5 stays the crates.io release. Binaries do not block it.
- The `binstall` metadata ships in 0.1.0 because a published manifest cannot be changed. It fixes the archive names described in the plan.
- On Windows the tools expand `*` and `?` in file arguments, without regard to case. `[` and `]` stand for themselves, and patterns and option values are left alone.

## 2026-12-25: how the binaries are built

- Linux binaries are `gnu`, built on Ubuntu 24.04, as 22.04 runners are being retired. The workflow fails if one needs a glibc newer than 2.35. `musl` has not been benchmarked, so it is not offered.
- Windows binaries link the C runtime statically.
- The workflow also takes a tag by hand, because `v0.1.0` predates it.
- The Homebrew formula and Scoop manifest are generated with the checksums and attached to the release. They are copied to their repositories by hand, so CI holds no token for other repositories.

## 2026-12-25: 0.2 is for large plain files

- Phases 7 to 9 are added to the plan. Nothing above 1 GiB has been measured.
- The matching loop comes first because it helps every input. A probe on one CPU over 512 MiB, matching only: per line against whole block took 383 ms against 62 ms for a rare literal, and 574 ms against 255 ms for `"status":(404|503),"ms":[0-9]{3}\.`. The probe did not build the line re-check.
- `pl-stat` uses segments before `pl-grep`, as it only has to merge summaries.
- Segments go into the core in Phase 8, one phase before their second user. Both users are planned, so this is within the rule that core code needs two.
- `pl-cat` is left out.

## 2026-12-25: the matching loop

- The block is searched by a second regex built from the parsed pattern, with `^` and `$` matching at newlines and newlines removed from everything else. Without that removal, a pattern that can run across lines, such as `(?s)x.*q|y`, rescanned the block from every line: 21 s instead of 0.09 s on 300,000 lines.
- Lines are still matched again on their own, as planned.
- `\A`, `\z`, `(?-m)` anchors and `(?R)` anchors are matched line by line.
- One CPU, 512 MiB of JSON lines, `-j1`, seconds before and after: rare literal 0.63 and 0.14, frequent literal 1.14 and 1.01, regular expression 1.02 and 0.44, `-i` 1.27 and 0.54, pattern with no literal 0.69 and 0.29, `-c` frequent 0.65 and 0.41.
- `memchr`, `regex-automata` and `regex-syntax` become direct dependencies of `pipelane-grep`, at the versions `regex` already locked.

## 2026-12-25: segments, as built

- A segment is 8 MiB. On one CPU over 512 MiB of JSON Lines, `pl-stat` took about 2% longer with segments, which is close to the noise. The size has not been tuned on more CPUs.
- Segments of a file share one handle, opened when the first of them is read. Opening the path once per segment would mix two files if a log were rotated during the run. This also means only files being read are held open.
- A file that shrinks during the run gives empty segments. One that grows is read to its end by the last segment, as 0.1 does.
- Unlike 0.1, a read error in one segment does not stop the other segments of that file. It is still reported, and the exit status is 2.

## 2026-12-25: why ordered `pl-grep` scales poorly on frequent matches

Profile on a 4 CPU runner: 1 GiB in 16 plain files, 805 MiB matching, `-j4`.

- Ordered took 0.81 s, `--unordered` 0.46 s.
- Most of the gap is spilling: with `--buffer-mem 256M`, ordered took 0.58 s, and with 1G, 0.55 s. Peak memory rose from 101 MiB to 295 and 390 MiB.
- Spilling to `/dev/shm` took 0.76 s, so disk speed is not the main cost.
- The rest may be lanes waiting their turn: 3.1 cores in use at 256M against 3.7 unordered. Not confirmed; `perf` only samples time on the CPU.
- The default budget stays at 64M. Segments of 8 MiB should keep buffered output small, which Phase 9 has to confirm.

## 2026-12-25: `pl-grep` on segments

- `-n` and `-m` do not split in 0.2. Numbering in the writer would add per-line work to the one serial step.
- `-c` and `-l` share a tally between the segments of a file, and the last to finish prints the line. With `-l`, the others stop reading once one has a match.

## 2026-12-26: lanes are held close to the writer

- A 4 CPU benchmark of 0.2 on 4 GiB in one plain file, frequent matches: ordered took 7.33 s against 4.95 s for 0.1.0, which read it on one lane.
- Cause: lanes ran up to 29 segments ahead of the writer, so output overflowed the 64 MiB budget and spilled. The writer now starts at most `-j` plus 2 inputs, counting the one next in line. On one CPU over 512 MiB, `-j4` and `-j8` then spilled nothing.
- This corrects the 2026-12-23 correction about lanes finishing only `-j` minus 1 files ahead. That holds while the first file is slow to search. When the writer is slow, pipelane keeps collecting results and lanes run much further, as the original entry said.
- Whether this fixes the runner's result is not yet measured.

## 2026-12-26: 0.2.0 is released on 4 GiB measurements

- The plan asks for benchmarks at tens of GiB, with data larger than memory and uncached runs reported separately. 0.2.0 is released without them, on runs at 1 GiB and 4 GiB, cached and within memory.
- The large benchmark can be done in a future minor version bump. `scripts/bench.py` has `--size-mb`, but no uncached runs yet.
- Claims about large files stay within what was measured: 4 GiB of plain text on 4 CPUs.

## 2026-12-26: 0.3 adds a directory walk

- `-r` for all three tools, kept small: no ignore rules or file type filters. The aim is log trees, not source trees.
- `pl-grep` comes first (Phase 10), then the other two and the release (Phase 11).
- On a 76 GB project tree on one machine, `rg --files` took 0.43 s, so the walk is finished before the search in the first version. This is one cached tree, not a general result.

## 2026-12-26: `pl-grep -r`, as built

- With no file argument, `-r` searches the current directory, as `grep -r` does, and prints paths without `./`.
- `walkdir` 2.5 rather than `ignore`: nothing of `ignore`'s rules is wanted. `same-file` finds the output file.
- A walked file that is also standard output is reported and left out, so that `pl-grep -r x . > out` ends.
- A file is binary if a NUL byte is in its first 32 KiB, after decompression. This also skips UTF-16 logs.
- One CPU, 70,000 small files, cached: first output after 0.12 to 0.16 s (`grep -r` 0.20 s), so the walk is finished before the search. Totals: `grep -r` 0.33 s, `-j1` 1.05 s, `-j4` 1.55 s, `-j4 --unordered` 0.75 s. Not measured on more CPUs or with a cold cache.

## 2026-12-26: held-back lanes are woken, not polling

The 1 ms poll added with the lane limit in 0.2.0 cost a millisecond for most files. With 70,000 named files, `-j1` took 23.6 s ordered and 0.68 s unordered.

## 2026-12-27: `-r` for `pl-cat` and `pl-stat`, and `--include`

- With no file argument, `-r` reads the current directory in all three, as decided for `pl-grep`.
- `--include` uses the `glob` crate that the core already has. It matches the file name, ignores case on Windows only, and may be repeated. Without `-r` it is a usage error, as it would otherwise do nothing.
- All three leave out a walked file that is also standard output, including `pl-stat`, which writes only at the end.

## 2026-12-27: 0.4 is about many small files

- Per-file work comes before batching, and a parallel walk waits for a measurement that calls for it.
- Seen on one CPU with 70,000 files: listing the tree with `find` took 33 ms, and `pl-grep -r` took 0.9 s with `-j1`, 2.0 s with `-j4` and 0.8 s with `-j4 --unordered`.
- That a new zero-filled buffer for each file is a large part of the cost is read from the code and an unresolved `libc` symbol in a profile. Phase 12 confirms it before changing anything.

## 2026-12-27: less work for each file

Each change timed alone on one CPU, 70,000 cached files of about 2 KB, `pl-grep -r`, median of 7, seconds:

| Build                        | `-j1` | `-j4` | `-j4 --unordered` |
|------------------------------|-------|-------|-------------------|
| 0.3.0                        | 0.81  | 1.66  | 0.56              |
| one read buffer in each lane | 0.64  | 1.53  | 0.42              |
| and one read for both checks | 0.48  | 1.28  | 0.34              |

- Reads went from 11 per file to 2. `grep -r` took 0.24 s.
- Ordered `-j4` varied between 1.1 and 1.7 s from run to run. It is what Phase 13 is for.
- Large files: no clear change, within the noise on one plain and one gzip file.
- **Dropped: keeping what the walk learns.** The walk reads names and types only, so splitting's lookup is the only one, not a second. Leaving walked files unsplit would save about 0.1 s at `-j1`, but large logs in a tree would lose their lanes.
- Not measured: more than one CPU, an uncached tree, Windows and macOS.

## 2026-12-28: small files go to lanes in groups of 16

`pl-grep`, ordered output only. A group holds neighbouring regular files of at most 64 KiB as stored; any other input is on its own. The limit on running ahead counts groups.

`Bench` on 4 CPUs, 20,000 files, `pl-grep -r`, seconds, one run for each size:

| Group size | Default lanes | `-j1` | `grep -r` |
|------------|---------------|-------|-----------|
| 4          | 0.23          | 0.31  | 0.14      |
| 16         | 0.19          | 0.26  | 0.14      |
| 64         | 0.20          | 0.27  | 0.15      |

- 16 is clearly better than 4, and 64 gained nothing over it.
- The 64 KiB limit was chosen, not measured.
- `pl-cat` and `pl-stat` are not grouped, and were not measured with groups.
- Not measured: time to first output, an uncached tree, Windows and macOS.

## 2026-12-28: 0.4.0 is released with higher `pl-cat` memory

From [a `Bench` run](https://github.com/kanutocd/pipelane-tools/actions/runs/52151518972) over 1 GiB of gzip files, against 0.3.0:

- Peak RSS of ordered `pl-cat` rose from 101 to 164 MiB on similar files and from 95 to 139 MiB with one big file. The cause is not confirmed.
- `pl-cat` took up to 5% longer on these files. Not investigated.

## 2026-12-27: 0.5 filters every file by name

- There is no 0.4.1. `--exclude` and `--exclude-dir` go into 0.5.0 with a wider `--include`.
- The filters apply to named files as well as walked ones, as GNU `grep` does. One rule is easier to remember than one that depends on `-r`.
- This changes behaviour: in 0.3 and 0.4, `-r --include '*.txt' a.log logs` reads `a.log`, and in 0.5 it does not. Cargo takes a patch release as compatible, so it is a minor release.
- `--include` without `-r` stops being a usage error.
- `--exclude` wins over `--include`. GNU `grep` lets their order decide.

## 2026-12-29: 0.6 and 0.7 follow real investigations

- 0.6 adds examples on public data, `pl-grep -v` and `-o`, and `pl-stat --raw`, `order by` and `limit`. Context lines wait for 0.7.
- This reverses the rule of no sorting or limits in the `pl-stat` expression. "Top 10" is common enough to be one command. Filtering stays with `pl-grep`.
- `order` needs `by` and a key, because a bare `desc` is ambiguous with several aggregates.
- Raw lines need `--raw`. Exposing `line` implicitly would be ambiguous for JSON that has a `line` key.
- Context output follows GNU `grep`, not a `zgrep` loop, so `--` also separates files. Context tests compare against `grep` on decompressed copies.

## 2026-12-29: 0.7.1 adds numeric lines and showcases

- Aggregates on `line` go into a patch release. They only turn a usage error into a result, so nothing that works today changes.
- Text after `by`, a number inside an aggregate: the place in the expression decides, so no new flag is needed.
- Showcases must let anyone fetch large data, and show composability and the expression language first.
- The slowdown gets one or two attempts with a fixed bar, because earlier ones did not move it. A new crate is avoided, as it needs a first publish by hand and trusted publishing. Moving the matcher into `pipelane-tools-core` bends the rule that code moves there when a second binary needs it, so note that again if it is kept.
