# Architecture

How `pl-cat`, `pl-grep` and `pl-stat` run, as of 0.7.0. For why they work this way, see [docs/decisions.md](decisions.md). The threads and channels underneath come from [pipelane](https://github.com/kanutocd/pipelane/blob/main/project-docs/ARCHITECTURE.md).

## Crates

```mermaid
flowchart TB
    cat["pipelane-cat<br/>pl-cat"] --> core["pipelane-tools-core"]
    grep["pipelane-grep<br/>pl-grep"] --> core
    stat["pipelane-stat<br/>pl-stat"] --> core
    cat --> pipelane
    grep --> pipelane
    stat --> pipelane
    core --> pipelane
```

Code moves into the core when a second binary needs it.

| Core module | Job                                                            |
|-------------|----------------------------------------------------------------|
| `args`      | Values of `-j` and `--buffer-mem`                              |
| `walk`      | `-r`, `--include`, `--exclude`, `--exclude-dir`                |
| `rotation`  | `--rotated`: each rotation family oldest first                 |
| `input`     | Opening inputs, gzip and binary detection, line-aligned blocks |
| `gzip`      | Decompressing every member of a gzip stream                    |
| `segments`  | Cutting large plain files into ranges                          |
| `ordered`   | Writing results in input order                                 |
| `spill`     | Buffers with a shared memory budget and temporary files        |
| `output`    | Standard output, including the Windows console                 |

## From arguments to work

```mermaid
flowchart TB
    args["Arguments"] --> wild["Expand * and ?<br/>Windows only"]
    wild --> walk["walk: filter file names,<br/>list directories under -r"]
    walk --> rot["rotation::sort<br/>with --rotated"]
    rot --> only{"pl-grep or pl-stat,<br/>reading only stdin?"}
    only -->|yes| blocks["Lanes share its blocks"]
    only -->|no| units["Lanes share inputs or segments"]
```

With `-m`, `-l` or `-q`, `pl-grep` treats stdin as a single unit instead, since lanes sharing it would read ahead of where the search has to stop.

The walk finishes before any file is read, and lists each directory in name order. It follows a symlink given as an argument, but none found on the way. A file it finds that is also standard output is reported and left out.

What a lane takes as one unit of work differs by tool:

| Tool                             | Unit                                                           |
|----------------------------------|----------------------------------------------------------------|
| `pl-cat`                         | An input                                                       |
| `pl-grep`, ordered or context    | A group of up to 16 small files, or one segment or other input |
| `pl-grep`, `--unordered` or `-q` | One segment or input                                           |
| `pl-stat`                        | A segment or other input                                       |

A plain regular file longer than 8 MiB is cut into segments of about that size, whatever `-j` is. A line belongs to the segment it starts in. Gzip files, stdin and pipes are not split, and `pl-grep` does not split with `-m` or context, or with `-n` when it prints lines. A file is small at 64 KiB or less, as stored.

## Reading

```mermaid
flowchart LR
    open["Open"] --> magic{"Starts like gzip?"}
    magic -->|yes| members["Decompress every member"]
    magic -->|no| plain["Plain bytes"]
    members --> blocks["Blocks: about 64 KiB,<br/>ending on a line"]
    plain --> blocks
```

Gzip is recognized by its first bytes, not by the file name. Zero padding after the last member is accepted, and other trailing data is an error.

Each lane reads through one reused buffer. A file found by a walk is called binary if a NUL byte is in its first 32 KiB, after decompression. `pl-grep` and `pl-stat` skip it, and `pl-cat` copies it. A line over 64 MiB is skipped and reported. `pl-cat` copies it in pieces instead, except with `--unordered` and several inputs, where another input's output could land inside it. Live stdin hands out lines as they arrive.

## Ordered output

`pl-cat` and `pl-grep` print in input order. For files, `write_in_order` and `write_in_groups` run a `pipe_ordered_n` stage whose lanes can also write. When `pl-grep` shares the blocks of stdin among lanes, it uses `pipe_ordered_n` directly and only the caller's thread writes.

The diagram shows the file case.

```mermaid
flowchart TB
    groups["Groups in input order"] --> wait{"Too far ahead<br/>of the turn?"}
    wait -->|yes| sleep["Sleep until the writer moves on"]
    sleep --> wait
    wait -->|no| mine{"Is it this group's turn?"}
    mine -->|yes| direct["Lane writes to stdout"]
    mine -->|no| buffer["Buffer in memory,<br/>then in a spill file"]
    direct --> writer["Writer, on the caller's thread:<br/>drains buffers in order"]
    buffer --> writer
    writer --> turn["Advance the turn, wake lanes"]
```

- `pl-cat` puts each input in a group of its own. With `-n`, it numbers lines as they are written.
- There is never a second writer: only the writer moves the turn, after writing everything before it.
- A lane may start at most `-j` + 2 groups counting from the turn, which limits how much gets buffered.
- Stdin is not read until it is next, so a live line is never held back in a buffer.
- All buffers share `--buffer-mem`. Spill files have no name and vanish when closed.
- After a message about an input, the rest of its group is buffered, so that messages stay in step with output.

For files, `--unordered` and `pl-grep -q` use `flat_pipe_n` instead, and write chunks as they arrive. For stdin shared among lanes, `--unordered` uses `pipe_n`.

## pl-grep matching

```mermaid
flowchart TB
    block["Block"] --> search["Block regex finds<br/>the next candidate"]
    search --> line["Take the line around it"]
    line --> check{"Line regex matches?"}
    check -->|no| search
    check -->|yes| mode{"-v?"}
    mode -->|no| emit["Select the matching line"]
    mode -->|yes| between["Select the lines before it,<br/>not the match itself"]
    emit --> search
    between --> search
```

The line regex decides what matches. The block regex is the same pattern with newlines removed from it, so no match runs into another line. Lines are tried one by one if the pattern has `\A`, `\z`, `(?-m)` or `(?R)` anchors, or the block regex cannot be built.

With `-v`, the lines after the last match are selected too. Each run of selected lines is handled in one step if there is no limit (`-m`, `-l` or `-q`) and either only a count is needed (`-c`), or the lines go out as they are, with no file name, line number or `-o`.

`-o` changes only what is printed: each non-empty match of a selected line, on its own line, with the same file name and line number as the line. Counts, `-m` and the exit status still go by selected lines. With `-v` and `-o` together, nothing is printed from the lines. Where alternatives overlap, `-o` takes the first that matches, not the longest as `grep` does.

The segments of a split file share a tally. The last one to finish prints the file's `-c` count or `-l` name.

With `-A`, `-B` or `-C`, `context.rs` does the output instead, and keeps the last lines of a block for the next. Each group of lines starts with `--`, and the writer of standard output drops the first one, so groups are separated across files too. A group must not be split by another file's output, so `--unordered` is ignored.

## pl-stat

```mermaid
flowchart TB
    expr["Expression, --raw"] --> s["Segments or stdin blocks"]
    s --> l0["Lane: Summary"]
    s --> l1["Lane: Summary"]
    s --> l2["Lane: Summary"]
    l0 --> merge["Merge on the caller's thread"]
    l1 --> merge
    l2 --> merge
    merge --> sort["Rows in group order"]
    sort --> order["order by, if given"]
    order --> limit["limit, if given"]
    limit --> table["Tab-separated table or JSON Lines"]
```

The expression is `AGGREGATE[, ...] [by FIELD[, ...]] [order by KEY [asc|desc]] [limit N]`. It is parsed before any input is read.

How a lane reads a line depends on the expression:

| Case                    | What is read                                          |
|-------------------------|-------------------------------------------------------|
| `count` alone           | Nothing: every line counts                            |
| Fields, without `--raw` | The line is parsed as JSON                            |
| `--raw` with `by line`  | The line's text, without `\n` or `\r\n`, is the group |
| `--raw` with `sum(line)` and the like | The line as a number, without surrounding spaces |

A line that is not JSON, or lacks a field the expression needs, or has it with the wrong type, is skipped. The total is reported on stderr.

With `--raw`, `line` is the only field. After `by` it is text, and bytes that are not UTF-8 are replaced. Inside an aggregate it is a number: a line that is not a finite one is skipped and counted.

The table is printed only at the end. Ordered mode merges summaries in input order, so for files, sums come out the same from run to run and for any `-j`. With `--unordered`, or blocks of stdin whose sizes vary, the last digits of a sum or average can differ. Percentiles use a log-bucket sketch, within 1% of the exact value.

`order by` and `limit` apply to the finished table. The sort is stable, so ties stay in group order. `limit` does not reduce what is held: more groups than `--max-groups` still ends the run with no table.

## Stopping and errors

- A problem with one input is reported on stderr, the run goes on, and the exit status is 2.
- A closed output pipe is not reported. In `pl-cat` and `pl-grep`, a failed write sets a shared stop flag, which is checked before each read.
- A thread blocked reading stdin cannot be cancelled, so `pl-cat` and `pl-grep` end such runs with `process::exit` when output fails.
- `pl-grep` exits with 1 if no line was selected and nothing went wrong. With `-q`, it exits with 0 as soon as it learns of a selected line.
- `pl-stat` exits with 2 and no table when it finds more than `--max-groups` groups.
