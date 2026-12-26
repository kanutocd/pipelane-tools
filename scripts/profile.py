#!/usr/bin/env python3
"""Why does ordered pl-grep scale less than --unordered on frequent matches?

    cargo build --release --locked
    python3 scripts/profile.py > profile.md

Searches the benchmark's plain files with several lane counts and memory
budgets, and reports the time, the CPU used and how often lanes slept. With
perf installed it also lists where the CPU time goes; build with
CARGO_PROFILE_RELEASE_DEBUG=1 CARGO_PROFILE_RELEASE_STRIP=false to get names.
Linux only.
"""

import argparse
import os
import platform
import shutil
import statistics
import subprocess
import time

from bench import FILES, ROOT, digest, generate
from pathlib import Path

PATTERN = '"status":200'


def measure(command, directory, out, runs):
    """Medians over `runs`, after one warm-up."""
    samples = []
    for run in range(runs + 1):
        with open(out, "wb") as stdout:
            start = time.perf_counter()
            child = subprocess.Popen(command, cwd=directory, stdout=stdout)
            _, status, usage = os.wait4(child.pid, 0)
            elapsed = time.perf_counter() - start
        child.returncode = os.waitstatus_to_exitcode(status)
        if child.returncode != 0:
            raise SystemExit(f"exit {child.returncode}: {command}")
        if run:
            samples.append((elapsed, usage.ru_utime, usage.ru_stime,
                            usage.ru_nvcsw, usage.ru_maxrss / 1024))
    return [statistics.median(column) for column in zip(*samples)]


def perf(command, directory, out, data):
    """The functions with the most CPU samples, or why there are none."""
    record = ["perf", "record", "-e", "cpu-clock", "-g", "-o", str(data), "--"]
    with open(out, "wb") as stdout:
        done = subprocess.run(record + command, cwd=directory, stdout=stdout,
                              stderr=subprocess.PIPE, text=True)
    if done.returncode == 0:
        done = subprocess.run(
            ["perf", "report", "-i", str(data), "--no-children", "-g", "none",
             "--percent-limit", "2", "--sort", "dso,symbol"],
            capture_output=True, text=True)
    if done.returncode != 0:
        return f"perf failed: {done.stderr.strip()[-300:]}"
    return "\n".join(line.rstrip() for line in done.stdout.splitlines()
                     if line.strip() and not line.startswith("#"))


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--size-mb", type=int, default=1024)
    parser.add_argument("--runs", type=int, default=5)
    parser.add_argument("--bin", type=Path, default=ROOT / "target/release")
    parser.add_argument("--work", type=Path, default=ROOT / "target/profile")
    args = parser.parse_args()
    grep = str((args.bin / "pl-grep").resolve())

    shutil.rmtree(args.work, ignore_errors=True)
    directory = args.work / "plain"
    files = generate(directory, [(args.size_mb << 20) // FILES] * FILES, compressed=False)
    out, reference = args.work / "out", args.work / "reference"
    with open(reference, "wb") as stdout:
        subprocess.run([grep, "-j1", "-F", PATTERN, *files], cwd=directory,
                       stdout=stdout, check=True)
    matched = reference.stat().st_size >> 20
    cpus = os.cpu_count()
    print(f"{platform.system()} {platform.machine()}, {cpus} CPUs, {args.size_mb} MiB "
          f"in {FILES} plain files, {matched} MiB of it matching, median of {args.runs}.")
    print("\nCores is CPU time over wall time. Sleeps are voluntary context switches.\n")

    lanes = sorted({1, 2, 4, cpus, 2 * cpus})
    # Enough lanes for some to get ahead, whatever the machine.
    many = max(4, cpus)
    cases = [(f"-j{n}", ["-j", str(n)], False) for n in lanes]
    cases += [(f"-j{n} --unordered", ["-j", str(n), "--unordered"], True) for n in lanes]
    # Ordered output waits in memory up to the budget, then goes to disk.
    cases += [(f"-j{many} --buffer-mem {size}", ["-j", str(many), "--buffer-mem", size], False)
              for size in ("0", "256M", "1G")]
    shared_memory = Path("/dev/shm")
    if shared_memory.is_dir():
        cases.append((f"-j{many} --spill-dir /dev/shm",
                      ["-j", str(many), "--spill-dir", str(shared_memory)], False))

    print("| Options | Seconds | User | System | Cores | Sleeps | Peak RSS MiB |")
    print("|---|---|---|---|---|---|---|")
    for name, options, unordered in cases:
        command = [grep, *options, "-F", PATTERN, *files]
        wall, user, system, sleeps, peak = measure(command, directory, out, args.runs)
        if digest(out, unordered) != digest(reference, unordered):
            raise SystemExit(f"different output: {name}")
        print(f"| {name} | {wall:.2f} | {user:.2f} | {system:.2f} | "
              f"{(user + system) / wall:.1f} | {sleeps:.0f} | {peak:.0f} |", flush=True)

    if not shutil.which("perf"):
        print("\nperf is not installed, so there is no list of functions.")
        return
    for name, options in (("ordered", []), ("unordered", ["--unordered"])):
        command = [grep, "-j", str(many), *options, "-F", PATTERN, *files]
        print(f"\n### Where the CPU time goes, {name}\n\n```")
        print(perf(command, directory, out, args.work / "perf.data"))
        print("```", flush=True)


if __name__ == "__main__":
    main()
