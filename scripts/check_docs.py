#!/usr/bin/env python3
"""Fails when the docs drift from the tools. Run by check.sh after a build.

Checks that relative links and anchors resolve, that the pl- commands shown in
the READMEs and in --help run, that speed figures are kept in one place, and
that the changelog agrees with the version.
"""

import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TOOLS = ("pl-cat", "pl-grep", "pl-stat")
CRATE_READMES = sorted(ROOT.glob("crates/*/README.md"))
problems = []


def read(path):
    return path.read_text(encoding="utf-8")


def without_code(text):
    return re.sub(r"^```.*?^```", "", text, flags=re.M | re.S)


def anchors(path):
    headings = re.findall(r"^#+ (.+)$", without_code(read(path)), flags=re.M)
    return {re.sub(r"[^\w\- ]", "", h.lower()).replace(" ", "-") for h in headings}


def check_links():
    tracked = subprocess.check_output(["git", "ls-files", "*.md"], cwd=ROOT, text=True)
    for name in tracked.split():
        path = ROOT / name
        for link in re.findall(r"\]\(([^)\s]+)\)", without_code(read(path))):
            if "://" in link:
                continue
            file, _, anchor = link.partition("#")
            target = path.parent / file if file else path
            if not target.exists():
                problems.append(f"{name}: {link} does not exist")
            elif anchor and anchor not in anchors(target):
                problems.append(f"{name}: no heading for {link}")


def sample_files(directory):
    """Files under the names that the examples use."""
    record = '{"path":"/a","ms":1,"status":500}\n'
    text = "GET /a status=500 500 error timeout healthcheck req-1f 12ms\n"
    (directory / "logs").mkdir()
    for name in ("app.log", "app.log.1", "access.log", "access.log.1"):
        (directory / name).write_text(text)
    for name in ("access.jsonl", "requests.jsonl", "logs/a.jsonl"):
        (directory / name).write_text(record)
    (directory / "logs" / "app.log").write_text(text)


def commands():
    """Each line that starts a pl- command, and where it is shown."""
    for path in [ROOT / "README.md", *CRATE_READMES]:
        for block in re.findall(r"^```sh\n(.*?)^```", read(path), flags=re.M | re.S):
            for line in block.splitlines():
                if line.startswith(TOOLS):
                    yield str(path.relative_to(ROOT)), line
    for tool in TOOLS:
        shown = subprocess.check_output([tool, "--help"], text=True)
        for line in shown.splitlines():
            if line.startswith(tuple(f"  {t} " for t in TOOLS)):
                yield f"{tool} --help", line.strip()


def check_commands():
    for source, command in commands():
        with tempfile.TemporaryDirectory() as directory:
            sample_files(Path(directory))
            # No example may depend on what the machine holds.
            run = subprocess.run(
                ["sh", "-c", command.replace("/var/log", "logs")],
                cwd=directory,
                stdin=subprocess.DEVNULL,
                capture_output=True,
                text=True,
                timeout=60,
            )
        # A tool early in a pipe can fail without failing the pipe.
        failed = run.returncode > 1 or any(f"{t}: " in run.stderr for t in TOOLS)
        if failed:
            problems.append(f"{source}: `{command}` failed: {run.stderr.strip()}")


def check_figures():
    for path in CRATE_READMES:
        if re.search(r"\d\s*×|\d+\.\d+ s\b", without_code(read(path))):
            name = path.relative_to(ROOT)
            problems.append(f"{name}: keep speed figures in the root README")


def check_changelog():
    version = re.search(r'^version = "([^"]+)"', read(ROOT / "Cargo.toml"), re.M)[1]
    log = read(ROOT / "CHANGELOG.md")
    released = re.search(r"^## (\d+\.\d+\.\d+)", log, re.M)[1]
    if "\n## Unreleased\n" not in log and released != version:
        problems.append(f"CHANGELOG.md: newest is {released}, the version is {version}")


check_links()
check_figures()
check_changelog()
if os.name == "posix":
    check_commands()
for problem in problems:
    print(problem, file=sys.stderr)
if problems:
    sys.exit(1)
print("ok: the docs agree with the tools")
