# Who is guessing SSH passwords?

The data is the 2,000-line OpenSSH sample from [Loghub](https://github.com/logpai/loghub).

You need `pl-grep` and `pl-stat` 0.6 or later on your `PATH` ([install](../../README.md#install)), and `curl`. From this directory:

```sh
sh fetch.sh    # one file into data/
sh run.sh
```

`pl-grep -o` takes the addresses out of the failed lines, and `pl-stat --raw` counts them. `order by` and `limit` keep the ten most frequent.

The counts are of log lines. A `message repeated 5 times` line counts once. An address typed as a user name would be counted too.

`sh test.sh` runs the same commands on a made-up log in `fixtures/` and compares the output with `expected.txt`. It downloads nothing.

The data is not part of this repository. See Loghub's terms and cite its paper if you use it.
