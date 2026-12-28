# A day on GitHub

What happened on GitHub on 1 January 2015? [GH Archive](https://www.gharchive.org) publishes public events as one gzipped JSON Lines file for each hour.

You need `pl-grep` and `pl-stat` on your `PATH` ([install](../../README.md#install)), and `curl`. From this directory:

```sh
sh fetch.sh    # 24 files into data/
sh run.sh
```

| Question | Command |
|---|---|
| What kinds of events were there? | `pl-stat 'count by type' FILE...` |
| How many commits were pushed? | `pl-grep -h '"type":"PushEvent"' FILE... \| pl-stat 'count, sum(payload.size), max(payload.size)'` |
| When were people pushing? | `pl-grep -c '"type":"PushEvent"' FILE...` |

Hours are in UTC. `payload.size` is the number of commits in a push in the 2015 data. Other years may differ, so check the fields before using another date.

`sh test.sh` runs the same commands on a few made-up events in `fixtures/` and compares the output with `expected.txt`. It downloads nothing.

The data is not part of this repository. See GH Archive and GitHub's terms before sharing it.
