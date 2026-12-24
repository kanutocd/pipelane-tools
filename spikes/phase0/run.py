#!/usr/bin/env python3
"""Phase 0 spike: build, generate .gz sets, check output, measure, print a table.

Needs Python 3.8+, cargo, gzip, grep and sort. Linux or macOS.
    python3 spikes/phase0/run.py                 # 1 GiB of text per set
    python3 spikes/phase0/run.py --size-mb 4096 --runs 7 -j 8
"""
import argparse, filecmp, gzip, os, platform, random, shlex, shutil, statistics, subprocess, sys, time
from pathlib import Path

HERE = Path(__file__).resolve().parent
STRATEGIES = ["stream", "buffer", "direct", "unordered"]
# Share of the set's text in each file, in the order the files are given.
SETS = {
    "even": [1 / 16] * 16,
    "skew-big-first": [0.5] + [0.5 / 15] * 15,
    "skew-big-last": [0.5 / 15] * 15 + [0.5],
}
# Literal patterns, so grep -F and the Rust regex agree.
OUTPUTS = {"light (~1%)": " status=500 ", "heavy (100%)": " status="}


def block(seed, lines=8000):
    rng = random.Random(seed)
    out = []
    for i in range(lines):
        status = 500 if rng.random() < 0.01 else rng.choice([200, 200, 200, 204, 304, 404])
        out.append(
            f"2026-12-23T10:{i % 60:02}:{rng.randrange(60):02}Z host=f{seed:02} "
            f"id={rng.getrandbits(64):016x} GET /api/items/{rng.randrange(100000)} "
            f"status={status} ms={rng.randrange(1, 900)}\n")
    return "".join(out).encode()


def make_set(root, name, shares, size_mb):
    folder = root / f"{name}-{size_mb}mb"
    folder.mkdir(parents=True, exist_ok=True)
    files = []
    for index, share in enumerate(shares):
        path = folder / f"{index:02}.log.gz"
        files.append(path)
        if path.exists():
            continue
        data, left = block(index), int(size_mb * 2**20 * share)
        partial = path.with_suffix(".part")
        with gzip.open(partial, "wb", compresslevel=6) as gz:
            while left > 0:
                piece = data[: data.rfind(b"\n", 0, left) + 1] if left < len(data) else data
                if not piece:
                    break
                gz.write(piece)
                left -= len(piece)
        partial.rename(path)
    return files


def command(binary, strategy, args, pattern, files):
    return [str(binary), strategy, str(args.jobs), str(args.mem_mb * 2**20),
            str(args.work_dir), pattern, *map(str, files)]


def measure(cmd):
    start = time.perf_counter()
    child = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    first = None
    while os.read(child.stdout.fileno(), 1 << 20):
        if first is None:
            first = time.perf_counter() - start
    errors = child.stderr.read().decode()
    _, status, usage = os.wait4(child.pid, 0)
    total = time.perf_counter() - start
    first = total if first is None else first  # no output at all
    child.returncode = status
    if status != 0:
        sys.exit(f"failed: {errors}")
    stats = dict(f.split("=") for f in errors.split() if "=" in f)
    if stats["rss_kb"] == "-":  # ru_maxrss is bytes on macOS, KiB elsewhere
        rss = usage.ru_maxrss / (2**20 if platform.system() == "Darwin" else 2**10)
    else:
        rss = int(stats["rss_kb"]) / 1024
    return {"first": first, "total": total, "rss": rss,
            "spill": int(stats["spill_peak"]) / 2**20, "overlap": int(stats["overlap"]) / 2**20}


def shell(script):
    return subprocess.run(["bash", "-c", f"set -o pipefail; {script}"], check=True,
                          capture_output=True, env={**os.environ, "LC_ALL": "C"}).stdout.decode()


def verify(binary, args, pattern, files, tag):
    """Returns the strategies whose output is wrong; keeps their output in work/failed."""
    names = " ".join(shlex.quote(str(f)) for f in files)
    quote = lambda path: shlex.quote(str(path))
    work = args.work_dir
    ordered, ordered_sorted, got = work / "ref.txt", work / "ref.sorted", work / "got.txt"
    sort = f"sort -T {quote(work)}"
    shell(f"gzip -dc {names} | grep -F {shlex.quote(pattern)} > {quote(ordered)}")
    shell(f"{sort} {quote(ordered)} > {quote(ordered_sorted)}")
    wrong = []
    for strategy in STRATEGIES:
        run = " ".join(map(shlex.quote, command(binary, strategy, args, pattern, files)))
        raw = work / "got.raw"
        shell(f"{run} > {quote(raw)} 2> {quote(work / 'got.stderr')}")
        unordered = strategy == "unordered"
        if unordered:
            shell(f"{sort} {quote(raw)} > {quote(got)}")
        want, have = (ordered_sorted, got) if unordered else (ordered, raw)
        if not filecmp.cmp(want, have, shallow=False):
            wrong.append(strategy)
            kept = HERE / "failed" / f"{tag}-{strategy}-{time.time_ns()}"
            kept.mkdir(parents=True)
            sizes = shell(f"wc -lc {quote(want)} {quote(raw)}")
            shutil.copy(raw, kept / "got.raw")
            shutil.copy(want, kept / "want.txt")
            difference = shell(f"cmp {quote(want)} {quote(have)} 2>&1 || true")
            if unordered:
                # Sort the saved output again: if it now matches, the first sort was at fault.
                again = work / "again.txt"
                shell(f"{sort} {quote(raw)} > {quote(again)}")
                same = filecmp.cmp(want, again, shallow=False)
                difference += f"sorted a second time: {'matches' if same else 'still differs'}\n"
                for label, flags in (("only in grep", "-23"), ("only in ours", "-13")):
                    lines = f"comm {flags} {quote(want)} {quote(again)}"
                    count = shell(f"{lines} | wc -l").strip()
                    sample = shell(f"{lines} | sed -n 1,3p | cut -c1-200")
                    difference += f"{label}: {count} lines\n{sample}"
                again.unlink()
            report = f"{strategy} {tag}: WRONG OUTPUT\n{sizes}{difference}saved in {kept}\n"
            (kept / "report.txt").write_text(report)
            print(report, file=sys.stderr, flush=True)
    for path in (ordered, ordered_sorted, got, work / "got.raw"):
        path.unlink(missing_ok=True)
    return wrong


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--size-mb", type=int, default=1024, help="uncompressed text per set")
    parser.add_argument("--runs", type=int, default=5, help="timed runs; the median is shown")
    parser.add_argument("-j", "--jobs", type=int, default=os.cpu_count())
    parser.add_argument("--mem-mb", type=int, default=64, help="memory budget for all buffers")
    parser.add_argument("--work-dir", type=Path, default=HERE / "target" / "work",
                        help="data and spill files; keep it off tmpfs")
    parser.add_argument("--no-verify", action="store_true")
    parser.add_argument("--verify-only", type=int, metavar="N",
                        help="check heavy output N times on each set, without timing")
    args = parser.parse_args()
    args.work_dir = args.work_dir.resolve()
    args.work_dir.mkdir(parents=True, exist_ok=True)

    subprocess.run(["cargo", "build", "--release", "--locked"], cwd=HERE, check=True,
                   env={**os.environ, "CARGO_TARGET_DIR": str(HERE / "target")})
    binary = HERE / "target" / "release" / "phase0-spike"

    failures = []
    if args.verify_only:
        for name, shares in SETS.items():
            files = make_set(args.work_dir, name, shares, args.size_mb)
            for attempt in range(1, args.verify_only + 1):
                wrong = verify(binary, args, OUTPUTS["heavy (100%)"], files, name)
                print(f"{name} {attempt}/{args.verify_only}: {', '.join(wrong) or 'ok'}", flush=True)
                failures += wrong
        sys.exit(1 if failures else 0)

    print(f"\n{platform.system()} {platform.machine()}, {os.cpu_count()} CPUs, -j {args.jobs}, "
          f"{args.size_mb} MiB per set, {args.mem_mb} MiB buffer budget, median of {args.runs}\n")
    print("| Set | Output | Strategy | First output s | Total s | Peak RSS MiB | Spill MiB | Overlap MiB |")
    print("|---|---|---|---|---|---|---|---|")
    for name, shares in SETS.items():
        files = make_set(args.work_dir, name, shares, args.size_mb)
        for label, pattern in OUTPUTS.items():
            if not args.no_verify:
                tag = f"{name}-{label.split()[0]}"
                failures += [f"{tag} {s}" for s in verify(binary, args, pattern, files, tag)]
            rows = [(s, s, args.jobs) for s in STRATEGIES] + [("stream -j1", "stream", 1)]
            results = {row[0]: [] for row in rows}
            for attempt in range(args.runs + 1):  # the first pass warms the cache
                shift = attempt % len(rows)
                for title, strategy, jobs in rows[shift:] + rows[:shift]:
                    one = argparse.Namespace(**{**vars(args), "jobs": jobs})
                    result = measure(command(binary, strategy, one, pattern, files))
                    if attempt:
                        results[title].append(result)
            for title, _, _ in rows:
                m = {k: statistics.median(r[k] for r in results[title]) for k in results[title][0]}
                print(f"| {name} | {label} | {title} | {m['first']:.3f} | {m['total']:.2f} | "
                      f"{m['rss']:.0f} | {m['spill']:.0f} | {m['overlap']:.1f} |", flush=True)
    if failures:
        sys.exit(f"WRONG OUTPUT, do not trust those rows: {', '.join(failures)}")


if __name__ == "__main__":
    main()
