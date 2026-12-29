#!/usr/bin/env python3
"""Times pl-grep, pl-cat and pl-stat against the tools the plan names, and on
uncompressed text pl-grep against rg.

    cargo build --release --locked
    python3 scripts/bench.py > bench.md

Each table has a key, such as single.frequent. --only takes keys, whole sets
(single) or one case in every set (frequent); --list prints the keys.

    python3 scripts/bench.py --only single.frequent,plain.frequent

To compare with a published version on the same machine:

    cargo install --locked --version 0.2.0 --root target/baseline \\
        pipelane-cat pipelane-grep pipelane-stat
    python3 scripts/bench.py --baseline target/baseline/bin --label 0.2.0

Every tool gets the same files in the same order, and its output is checked
before its time is reported. Missing tools are left out and named. Unix only.
"""

import argparse
import gzip
import json
import os
import platform
import random
import shlex
import shutil
import statistics
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FILES = 16
PATHS = ["/", "/login", "/search", "/cart", "/checkout", "/api/items"]


# The second half of a key, for each table title. The first half is the set.
CASES = {
    "search, rare matches": "rare",
    "search, frequent matches": "frequent",
    "search, regular expression": "regex",
    "search": "search",
    "decompress": "cat",
    "print": "cat",
    "aggregate": "stat",
}
# The cases of each set, in the order they run.
KEYS = {
    "similar": ["rare", "frequent", "cat", "stat"],
    "skewed": ["rare", "frequent", "cat", "stat"],
    "plain": ["rare", "frequent", "regex", "stat"],
    "single": ["rare", "frequent", "regex", "stat"],
    "many": ["search", "cat", "stat"],
}


def select(only, plain_only):
    """The keys to run. Empty `only` means all of them."""
    keys = [f"{name}.{case}" for name, cases in KEYS.items() for case in cases
            if not (plain_only and name in ("similar", "skewed"))]
    wanted = [w for w in only.replace(",", " ").split() if w]
    if not wanted:
        return set(keys)
    chosen = set()
    for word in wanted:
        found = [k for k in keys if word == k or word in k.split(".")]
        if not found:
            raise SystemExit(f"nothing is called {word!r}; see --list")
        chosen.update(found)
    return chosen


def generate(directory, shares, compressed=True):
    """Writes one log per share of about that many bytes of text, oldest first."""
    directory.mkdir(parents=True)
    rng = random.Random(1)
    names = []
    for index, share in enumerate(shares):
        lines, size = [], 0
        for n in range(4000):
            draw = rng.random()
            status = 503 if draw < 0.001 else 200 if draw < 0.7 else 404
            line = json.dumps(
                {"file": index, "n": n, "path": rng.choice(PATHS),
                 "status": status, "ms": round(rng.expovariate(0.02), 3),
                 "id": f"{rng.getrandbits(64):016x}"},
                separators=(",", ":"))
            lines.append(line)
            size += len(line) + 1
        block = ("\n".join(lines) + "\n").encode()
        name = f"log-{index:02}.gz" if compressed else f"log-{index:02}.log"
        with (gzip.open(directory / name, "wb", compresslevel=6) if compressed
              else open(directory / name, "wb")) as out:
            for _ in range(max(1, share // size)):
                out.write(block)
        names.append(name)
    return names


def measure(command, directory, out, runs):
    """Median seconds and peak RSS of a shell command, after one warm-up."""
    times, peaks = [], []
    for run in range(runs + 1):
        with open(out, "wb") as stdout:
            start = time.perf_counter()
            child = subprocess.Popen(["sh", "-c", command], cwd=directory, stdout=stdout)
            _, status, usage = os.wait4(child.pid, 0)
            elapsed = time.perf_counter() - start
        child.returncode = os.waitstatus_to_exitcode(status)
        if child.returncode != 0:
            raise SystemExit(f"exit {child.returncode}: {command}")
        if run:
            times.append(elapsed)
            divisor = 1 << 20 if sys.platform == "darwin" else 1 << 10
            peaks.append(usage.ru_maxrss / divisor)
    return statistics.median(times), max(peaks)


def digest(path, unordered):
    reader = "LC_ALL=C sort" if unordered else "cat"
    command = f"{reader} {shlex.quote(str(path))} | cksum"
    return subprocess.check_output(command, shell=True)


def counts(path):
    """The count of each path in a table from pl-stat or agrind."""
    found = {}
    for line in path.read_text().splitlines():
        row = json.loads(line)
        for row in row if isinstance(row, list) else [row]:
            found[row["path"]] = row.get("count", row.get("_count"))
    return found


def cases(tools, files):
    """(title, [(label, needed tool, command, unordered)]). The first of each
    case is the reference that the others are checked against."""
    names = " ".join(files)
    grep, cat, stat = (shlex.quote(str(tools / t)) for t in ("pl-grep", "pl-cat", "pl-stat"))
    for kind, pattern in (("rare", '"status":503'), ("frequent", '"status":200')):
        p = shlex.quote(pattern)
        yield f"search, {kind} matches", [
            ("zgrep loop", "zgrep", f"for f in {names}; do zgrep -H -F {p} $f; done", False),
            ("rg -z --sort path", "rg", f"rg -z -F -H -N --sort path {p} {names}", False),
            ("rg -z", "rg", f"rg -z -F -H -N {p} {names}", True),
            ("pl-grep -j1", None, f"{grep} -j1 -F {p} {names}", False),
            ("pl-grep", None, f"{grep} -F {p} {names}", False),
            ("pl-grep --unordered", None, f"{grep} --unordered -F {p} {names}", True),
        ]
    yield "decompress", [
        ("zcat", "zcat", f"zcat -f {names}", False),
        ("pl-cat -j1", None, f"{cat} -j1 {names}", False),
        ("pl-cat", None, f"{cat} {names}", False),
        ("pl-cat --unordered", None, f"{cat} --unordered {names}", True),
    ]
    query = "'count, avg(ms), p95(ms) by path'"
    angle = "'* | json | count, average(ms), p95(ms) by path'"
    yield "aggregate", [
        ("pl-stat -j1", None, f"{stat} -j1 --json {query} {names}", False),
        ("pl-stat", None, f"{stat} --json {query} {names}", False),
        ("pl-stat --unordered", None, f"{stat} --unordered --json {query} {names}", False),
        ("zcat \\| agrind", "agrind", f"zcat -f {names} | agrind -o json {angle}", False),
    ]


def plain_cases(tools, files):
    """pl-grep, rg and pl-stat on uncompressed text, in the shape of cases()."""
    grep, stat = (shlex.quote(str(tools / t)) for t in ("pl-grep", "pl-stat"))
    names = " ".join(files)
    searches = (
        ("rare matches", "-F " + shlex.quote('"status":503')),
        ("frequent matches", "-F " + shlex.quote('"status":200')),
        ("regular expression", shlex.quote(r'"status":(404|503),"ms":[0-9]{3}\.')),
    )
    for kind, search in searches:
        if len(files) > 1:
            yield f"search, {kind}", [
                ("rg --sort path", "rg", f"rg -H -N --sort path {search} {names}", False),
                ("rg", "rg", f"rg -H -N {search} {names}", True),
                ("pl-grep -j1", None, f"{grep} -j1 {search} {names}", False),
                ("pl-grep", None, f"{grep} {search} {names}", False),
                ("pl-grep --unordered", None, f"{grep} --unordered {search} {names}", True),
            ]
        else:
            yield f"search, {kind}", [
                ("rg FILE", "rg", f"rg -N {search} {names}", False),
                ("pl-grep FILE", None, f"{grep} {search} {names}", False),
                ("cat FILE \\| rg", "rg", f"cat {names} | rg -N {search}", False),
                ("cat FILE \\| pl-grep", None, f"cat {names} | {grep} {search}", False),
                ("cat FILE \\| pl-grep --unordered", None,
                 f"cat {names} | {grep} --unordered {search}", True),
            ]
    query = "--json 'count, avg(ms), p95(ms) by path'"
    rows = [
        ("pl-stat -j1", None, f"{stat} -j1 {query} {names}", False),
        ("pl-stat", None, f"{stat} {query} {names}", False),
        ("pl-stat --unordered", None, f"{stat} --unordered {query} {names}", False),
    ]
    if len(files) == 1:
        # Stdin is already split across lanes, unlike a file.
        rows.append(("cat FILE \\| pl-stat", None, f"cat {names} | {stat} {query}", False))
    yield "aggregate", rows


def generate_tree(directory, count):
    """Writes `count` small JSON logs under directory/tree, 100 to a folder."""
    rng = random.Random(1)
    blocks = []
    for _ in range(64):
        lines = []
        for _ in range(16):
            status = 503 if rng.random() < 0.001 else 200 if rng.random() < 0.7 else 404
            lines.append(json.dumps(
                {"path": rng.choice(PATHS), "status": status,
                 "ms": round(rng.expovariate(0.02), 3)}, separators=(",", ":")))
        blocks.append("\n".join(lines) + "\n")
    for index in range(count):
        folder = directory / "tree" / f"{index // 100:04}"
        if index % 100 == 0:
            folder.mkdir(parents=True)
        (folder / f"{index % 100:02}.log").write_text(blocks[index % len(blocks)])


def tree_cases(tools):
    """Many small files, named as arguments and found by -r."""
    grep, cat, stat = (shlex.quote(str(tools / t)) for t in ("pl-grep", "pl-cat", "pl-stat"))
    # The shell expands this in path order, the order -r uses.
    named = "tree/*/*.log"
    p = "-F " + shlex.quote('"status":200')
    yield "search", [
        ("rg --sort path", "rg", f"rg -H -N --sort path {p} tree", False),
        ("rg", "rg", f"rg -H -N {p} tree", True),
        ("grep -r", None, f"grep -r {p} tree", True),
        ("pl-grep -j1 FILES", None, f"{grep} -j1 {p} {named}", False),
        ("pl-grep FILES", None, f"{grep} {p} {named}", False),
        ("pl-grep -j1 -r", None, f"{grep} -j1 -r {p} tree", False),
        ("pl-grep -r", None, f"{grep} -r {p} tree", False),
        ("pl-grep -r --unordered", None, f"{grep} --unordered -r {p} tree", True),
    ]
    yield "print", [
        ("find \\| sort \\| xargs cat", None,
         "find tree -type f | LC_ALL=C sort | xargs cat", False),
        ("pl-cat -j1 FILES", None, f"{cat} -j1 {named}", False),
        ("pl-cat FILES", None, f"{cat} {named}", False),
        ("pl-cat -r", None, f"{cat} -r tree", False),
    ]
    query = "--json 'count, avg(ms), p95(ms) by path'"
    yield "aggregate", [
        ("pl-stat FILES", None, f"{stat} {query} {named}", False),
        ("pl-stat -r", None, f"{stat} -r {query} tree", False),
    ]


def with_baseline(rows, tools, baseline, label):
    """Follows each row of our own tools with the same command from `baseline`."""
    for row in rows:
        yield row
        name, needs, command, unordered = row
        # Only our own commands, and -r is newer than the builds compared with.
        ours = f"{tools}/" in command and " -r " not in command
        if needs is None and baseline and ours:
            other = command.replace(f"{tools}/", f"{baseline}/")
            yield f"{name} ({label})", needs, other, unordered


def report(label, cases, directory, work, missing, runs):
    """Measures each case and checks its rows against the first one."""
    out, reference = work / "out", work / "reference"
    for title, rows in cases:
        print(f"\n### {label}: {title}\n")
        print("| Command | Seconds | Peak RSS MiB |\n|---|---|---|")
        first = None
        for name, needs, command, unordered in rows:
            if needs in missing:
                continue
            seconds, peak = measure(command, directory, out, runs)
            if first is None:
                out.replace(reference)
                first = command
            elif title == "aggregate":
                if counts(out) != counts(reference):
                    raise SystemExit(f"different counts: {command}")
            elif digest(out, unordered) != digest(reference, unordered):
                raise SystemExit(f"different output: {command}\nfrom: {first}")
            print(f"| {name} | {seconds:.2f} | {peak:.0f} |", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--size-mb", type=int, default=1024, help="text in each set")
    parser.add_argument("--runs", type=int, default=5)
    parser.add_argument("--tree-files", type=int, default=20_000,
                        help="files in the many-small-files set; named ones must "
                             "fit on a command line")
    parser.add_argument("--bin", type=Path, default=ROOT / "target/release")
    parser.add_argument("--work", type=Path, default=ROOT / "target/bench")
    parser.add_argument("--plain-only", action="store_true",
                        help="only the cases on uncompressed text")
    parser.add_argument("--only", default="",
                        help="keys, sets or cases to run, separated by commas")
    parser.add_argument("--list", action="store_true", help="print the keys and exit")
    parser.add_argument("--baseline", type=Path,
                        help="directory of other builds of the tools to time too")
    parser.add_argument("--label", default="baseline",
                        help="what to call the --baseline rows")
    args = parser.parse_args()
    if args.list:
        print("\n".join(f"{n}.{c}" for n, cases in KEYS.items() for c in cases))
        return
    chosen = select(args.only, args.plain_only)
    for directory in filter(None, (args.bin, args.baseline)):
        for tool in ("pl-grep", "pl-cat", "pl-stat"):
            if not (directory / tool).exists():
                raise SystemExit(f"{directory / tool} is missing")

    shutil.rmtree(args.work, ignore_errors=True)
    missing = sorted(t for t in ("zgrep", "zcat", "rg", "agrind") if not shutil.which(t))
    print(f"{platform.system()} {platform.machine()}, {os.cpu_count()} CPUs, "
          f"{args.size_mb} MiB of text per set, median of {args.runs}.")
    if args.only:
        print(f"\nOnly: {args.only}.")
    print("\nPeak RSS cannot read below the size of this script, about 17 MiB. "
          "For rg on one file it can include the mapped file.")
    if args.baseline:
        print(f"\nRows marked ({args.label}) are that build, on the same machine.")
    if missing:
        print(f"\nNot installed, so left out: {', '.join(missing)}.")
    if "rg" not in missing:
        version = subprocess.check_output(["rg", "--version"], text=True).splitlines()[0]
        print(f"\n{version}.")
    total = args.size_mb << 20
    even = [total // FILES] * FILES
    skewed = [total // 2] + [total // 2 // (FILES - 1)] * (FILES - 1)
    tools = args.bin.resolve()
    baseline = args.baseline.resolve() if args.baseline else None

    def picked(name, rows):
        """The tables of a set that were asked for, with the baseline's rows."""
        return [(title, list(with_baseline(r, tools, baseline, args.label)))
                for title, r in rows if f"{name}.{CASES[title]}" in chosen]

    sets = [("similar", "Similar files", "even", even, True, cases),
            ("skewed", "Oldest file holds half", "skewed", skewed, True, cases),
            ("plain", "Plain files", "plain", even, False, plain_cases),
            ("single", "One plain file", "single", [total], False, plain_cases)]
    for name, label, folder, shares, compressed, make_cases in sets:
        if not any(key.startswith(f"{name}.") for key in chosen):
            continue
        directory = args.work / folder
        files = generate(directory, shares, compressed)
        report(label, picked(name, make_cases(tools, files)), directory, args.work, missing, args.runs)
        # The sets are large; keep one at a time on disk.
        shutil.rmtree(directory)

    if any(key.startswith("many.") for key in chosen):
        directory = args.work / "many"
        generate_tree(directory, args.tree_files)
        report(f"{args.tree_files} small files", picked("many", tree_cases(tools)),
               directory, args.work, missing, args.runs)
        shutil.rmtree(directory)


if __name__ == "__main__":
    main()
