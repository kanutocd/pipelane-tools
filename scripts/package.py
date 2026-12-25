#!/usr/bin/env python3
"""Release archives, checksums and package manifests for pipelane-tools.

    package.py archive   TAG TARGET BIN_DIR SOURCE OUT
    package.py smoke     TAG ARCHIVE
    package.py manifests TAG DIST

The archive names are fixed by the binstall metadata in each binary crate.
Used by .github/workflows/release.yml.
"""

import gzip
import hashlib
import json
import subprocess
import sys
import tarfile
import tempfile
import zipfile
from pathlib import Path

NAME = "pipelane-tools"
REPO = "https://github.com/kanutocd/pipelane-tools"
DESCRIPTION = "Parallel cat, grep and statistics for plain and gzip logs"
TOOLS = ("pl-cat", "pl-grep", "pl-stat")
TARGETS = (
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "x86_64-apple-darwin",
    "aarch64-apple-darwin",
    "x86_64-pc-windows-msvc",
)


def stem(tag, target):
    return f"{NAME}-{tag}-{target}"


def archive_name(tag, target):
    return stem(tag, target) + (".zip" if "windows" in target else ".tar.gz")


def archive(tag, target, bin_dir, source, out):
    """One directory, named like the archive, with the tools and the license."""
    suffix = ".exe" if "windows" in target else ""
    files = [Path(bin_dir) / (tool + suffix) for tool in TOOLS]
    files += [Path(source) / "LICENSE", Path(source) / "README.md"]
    Path(out).mkdir(parents=True, exist_ok=True)
    path = Path(out) / archive_name(tag, target)
    if suffix:
        with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as zipped:
            for file in files:
                zipped.write(file, f"{stem(tag, target)}/{file.name}")
    else:
        with tarfile.open(path, "w:gz") as tarred:
            for file in files:
                tarred.add(file, f"{stem(tag, target)}/{file.name}")
    print(path)


def smoke(tag, path):
    """Unpacks an archive and runs each tool from it."""
    path = Path(path).resolve()
    with tempfile.TemporaryDirectory() as temp:
        if path.suffix == ".zip":
            with zipfile.ZipFile(path) as zipped:
                zipped.extractall(temp)
            top, suffix = path.name.removesuffix(".zip"), ".exe"
        else:
            with tarfile.open(path) as tarred:
                tarred.extractall(temp)
            top, suffix = path.name.removesuffix(".tar.gz"), ""
        cat, grep, stat = (str(Path(temp) / top / (tool + suffix)) for tool in TOOLS)

        def run(command, data=b""):
            done = subprocess.run(command, input=data, capture_output=True, check=True)
            return done.stdout.replace(b"\r\n", b"\n")

        for tool, binary in zip(TOOLS, (cat, grep, stat)):
            got = run([binary, "--version"]).decode().strip()
            want = f"{tool} {tag.removeprefix('v')}"
            if got != want:
                raise SystemExit(f"{tool} says {got!r}, not {want!r}")
        log = Path(temp) / "log.gz"
        log.write_bytes(gzip.compress(b"hit\nmiss\n"))
        got = run([stat, "count"], run([grep, "hit"], run([cat, str(log)])))
        if got != b"count\n1\n":
            raise SystemExit(f"the tools printed {got!r}")
    print(f"{path.name}: all three tools run")


def formula(version, urls, sums):
    def block(os_name, arm, intel):
        lines = [f"  on_{os_name} do"]
        for arch, target in (("arm", arm), ("intel", intel)):
            lines += [
                f"    on_{arch} do",
                f'      url "{urls[target]}"',
                f'      sha256 "{sums[target]}"',
                "    end",
            ]
        return "\n".join(lines + ["  end"])

    tools = ", ".join(f'"{tool}"' for tool in TOOLS)
    return f"""class PipelaneTools < Formula
  desc "{DESCRIPTION}"
  homepage "{REPO}"
  version "{version}"
  license "MIT"

{block("macos", "aarch64-apple-darwin", "x86_64-apple-darwin")}

{block("linux", "aarch64-unknown-linux-gnu", "x86_64-unknown-linux-gnu")}

  def install
    bin.install {tools}
  end

  test do
    assert_equal "count\\n1\\n", pipe_output("#{{bin}}/pl-stat count", "x\\n")
  end
end
"""


def scoop(tag, urls, sums):
    target = "x86_64-pc-windows-msvc"
    base = f"{REPO}/releases/download/v$version"
    return {
        "version": tag.removeprefix("v"),
        "description": DESCRIPTION,
        "homepage": REPO,
        "license": "MIT",
        "architecture": {
            "64bit": {
                "url": urls[target],
                "hash": sums[target],
                "extract_dir": stem(tag, target),
            }
        },
        "bin": [f"{tool}.exe" for tool in TOOLS],
        "checkver": "github",
        "autoupdate": {
            "architecture": {
                "64bit": {
                    "url": f"{base}/{archive_name('v$version', target)}",
                    "extract_dir": stem("v$version", target),
                }
            },
            "hash": {"url": "$baseurl/SHA256SUMS"},
        },
    }


def manifests(tag, dist):
    """SHA256SUMS, a Homebrew formula and a Scoop manifest, beside the archives."""
    dist = Path(dist)
    sums, urls = {}, {}
    for target in TARGETS:
        name = archive_name(tag, target)
        sums[target] = hashlib.sha256((dist / name).read_bytes()).hexdigest()
        urls[target] = f"{REPO}/releases/download/{tag}/{name}"
    lines = [f"{sums[t]}  {archive_name(tag, t)}\n" for t in TARGETS]
    (dist / "SHA256SUMS").write_text("".join(lines))
    (dist / f"{NAME}.rb").write_text(formula(tag.removeprefix("v"), urls, sums))
    (dist / f"{NAME}.json").write_text(json.dumps(scoop(tag, urls, sums), indent=4) + "\n")


if __name__ == "__main__":
    commands = {"archive": archive, "smoke": smoke, "manifests": manifests}
    if len(sys.argv) < 2 or sys.argv[1] not in commands:
        raise SystemExit(__doc__)
    commands[sys.argv[1]](*sys.argv[2:])
