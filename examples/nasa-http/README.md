# What did the NASA web server see?

The data is one month of requests to the NASA Kennedy Space Center web server, July 1995: 1.9 million lines in one gzip file, from the [Internet Traffic Archive](https://ita.ee.lbl.gov/html/contrib/NASA-HTTP.html). The archive says the traces may be freely redistributed.

You need `pl-cat`, `pl-grep` and `pl-stat` 0.7 or later on your `PATH` ([install](../../README.md#install)), `curl` and `awk`. From this directory:

```sh
sh fetch.sh    # 20 MB into data/
sh run.sh
```

`run.sh` answers five questions:

| Question | How |
|---|---|
| Which status codes came back? | `pl-grep -o` takes the code out, `pl-stat --raw` counts it |
| Which paths were not found most? | the same, on the path of each 404 |
| Which hours of the day were busiest? | the same, on the hour of each request |
| How large were the responses, by file type? | `awk` writes JSON Lines, and `pl-stat` gives percentiles |
| What led up to the first server error? | `pl-grep -B3` |

`pl-stat` takes numbers from JSON Lines only, so the size question needs `awk`. The percentiles are within 1% of the exact value, and are printed unrounded.

The paths are as clients sent them, so some are not real paths. The three lines before an error are the server's previous requests, from any client.

`sh test.sh` runs the same commands on a made-up log in `fixtures/` and compares the output with `expected.txt`. It downloads nothing.
