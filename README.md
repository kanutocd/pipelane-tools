# pipelane-tools

Unix-style tools for text streams and many files, built on [pipelane](https://github.com/kanutocd/pipelane).

**Status:** `pl-grep` searches in both modes. Its other options, `pl-cat` and `pl-stat` are not implemented yet.

| Binary    | Job                                                    |
|-----------|--------------------------------------------------------|
| `pl-cat`  | Decompress many files in parallel and emit their lines |
| `pl-grep` | Search plain and gzip files                            |
| `pl-stat` | Summarize lines or JSON Lines                          |

## pl-grep

```sh
pl-grep 'status=(500|502)' app.log*            # files in the order given
pl-grep --rotated ' 500 ' access.log*          # oldest first
pl-grep --unordered timeout app.log* | head    # lines as they are found
```

`pl-grep --help` lists the options. It differs from `zgrep -E` in these ways:

- Patterns use [Rust `regex` syntax](https://docs.rs/regex/latest/regex/#syntax), which has no back-references, for example.
- Binary files are printed like text, not summarized as `binary file matches`.
- A line longer than 64 MiB is skipped and reported.
- The exit status is 0 even with no match, until the v1 exit statuses are added.

See [the plan](docs/plan.md) and [contributing](CONTRIBUTING.md).
