#!/usr/bin/env python3
"""Times pl-grep, pl-cat and pl-stat against the tools the plan names.

    cargo build --release --locked
    python3 scripts/bench.py > bench.md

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


def generate(directory, total, skewed):
    """Writes FILES gzip logs, oldest first. Skewed: the oldest holds half."""
    directory.mkdir(parents=True)
    rng = random.Random(1)
    shares = [total // FILES] * FILES
    if skewed:
        shares = [total // 2] + [total // 2 // (FILES - 1)] * (FILES - 1)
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
        name = f"log-{index:02}.gz"
        with gzip.open(directory / name, "wb", compresslevel=6) as out:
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


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--size-mb", type=int, default=1024, help="text in each set")
    parser.add_argument("--runs", type=int, default=5)
    parser.add_argument("--bin", type=Path, default=ROOT / "target/release")
    parser.add_argument("--work", type=Path, default=ROOT / "target/bench")
    args = parser.parse_args()
    for tool in ("pl-grep", "pl-cat", "pl-stat"):
        if not (args.bin / tool).exists():
            raise SystemExit(f"{args.bin / tool} is missing; build with --release")

    shutil.rmtree(args.work, ignore_errors=True)
    missing = sorted(t for t in ("zgrep", "zcat", "rg", "agrind") if not shutil.which(t))
    print(f"{platform.system()} {platform.machine()}, {os.cpu_count()} CPUs, "
          f"{args.size_mb} MiB of text in {FILES} gzip files, median of {args.runs}.")
    print("\nPeak RSS cannot read below the size of this script, about 17 MiB.")
    if missing:
        print(f"\nNot installed, so left out: {', '.join(missing)}.")
    for label, skewed in (("Similar files", False), ("Oldest file holds half", True)):
        directory = args.work / ("skewed" if skewed else "even")
        files = generate(directory, args.size_mb << 20, skewed)
        out, reference = args.work / "out", args.work / "reference"
        for title, rows in cases(args.bin.resolve(), files):
            print(f"\n### {label}: {title}\n")
            print("| Command | Seconds | Peak RSS MiB |\n|---|---|---|")
            first = None
            for name, needs, command, unordered in rows:
                if needs in missing:
                    continue
                seconds, peak = measure(command, directory, out, args.runs)
                if first is None:
                    out.replace(reference)
                    first = command
                elif title == "aggregate":
                    if counts(out) != counts(reference):
                        raise SystemExit(f"different counts: {command}")
                elif digest(out, unordered) != digest(reference, unordered):
                    raise SystemExit(f"different output: {command}\nfrom: {first}")
                print(f"| {name} | {seconds:.2f} | {peak:.0f} |", flush=True)


if __name__ == "__main__":
    main()
