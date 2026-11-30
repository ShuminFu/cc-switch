#!/usr/bin/env python3
"""Symbolicate a CC Switch crash report (PLAT-07).

Release builds are stripped, so `crash.log` backtraces show `<unknown>`
frames. Each report also has a "Symbolication" section listing every frame
as an offset from the `cc_switch_crash_anchor` function. Given an
*unstripped* build of the same version and target, this script resolves
those offsets to function names and source lines.

Build the unstripped binary from the release tag with the same toolchain:

    CARGO_PROFILE_RELEASE_STRIP=none cargo build --release

Usage:

    scripts/symbolicate-crash.py crash.log path/to/unstripped/cc-switch [--report N]

Needs `llvm-nm` + `llvm-symbolizer` (preferred) or binutils `nm` + `addr2line`.
"""

from __future__ import annotations

import argparse
import re
import shutil
import subprocess
import sys

ANCHOR = "cc_switch_crash_anchor"


def parse_reports(text: str) -> list[dict]:
    reports = []
    for block in text.split("[CRASH REPORT]")[1:]:
        anchor = re.search(r"^anchor: (\S+) = 0x([0-9a-f]+)", block, re.M)
        if not anchor:
            continue
        frames = [
            int(m.group(2), 16) * (-1 if m.group(1) == "-" else 1)
            for m in re.finditer(r"^frame \d+: ([+-])0x([0-9a-f]+)", block, re.M)
        ]
        version = re.search(r"^version: (.+)$", block, re.M)
        target = re.search(r"^target: (.+)$", block, re.M)
        message = re.search(r"^Message: (.+)$", block, re.M)
        reports.append(
            {
                "frames": frames,
                "version": version.group(1) if version else "?",
                "target": target.group(1) if target else "?",
                "message": message.group(1) if message else "?",
            }
        )
    return reports


def anchor_address(binary: str) -> int:
    nm = shutil.which("llvm-nm") or shutil.which("nm")
    if not nm:
        sys.exit("error: need llvm-nm or nm on PATH")
    out = subprocess.run([nm, binary], capture_output=True, text=True, check=True).stdout
    for line in out.splitlines():
        parts = line.split()
        # Mach-O prefixes C symbols with an underscore.
        if len(parts) >= 3 and parts[-1].lstrip("_") == ANCHOR:
            return int(parts[0], 16)
    sys.exit(f"error: {ANCHOR} not found; is the binary unstripped and the same version?")


def symbolize(binary: str, addresses: list[int]) -> list[str]:
    hexes = [f"0x{a:x}" for a in addresses]
    if shutil.which("llvm-symbolizer"):
        cmd = ["llvm-symbolizer", f"--obj={binary}", "--demangle", "--inlining=false"]
        out = subprocess.run(cmd + hexes, capture_output=True, text=True, check=True).stdout
        # One "function\nfile:line\n\n" block per address.
        blocks = [b for b in out.strip("\n").split("\n\n")]
        return [" @ ".join(b.splitlines()[:2]) for b in blocks]
    if shutil.which("addr2line"):
        cmd = ["addr2line", "-f", "-C", "-e", binary]
        lines = subprocess.run(cmd + hexes, capture_output=True, text=True, check=True).stdout.splitlines()
        return [f"{lines[i]} @ {lines[i + 1]}" for i in range(0, len(lines) - 1, 2)]
    sys.exit("error: need llvm-symbolizer or addr2line on PATH")


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("crash_log")
    ap.add_argument("binary", help="unstripped build of the same version and target")
    ap.add_argument("--report", type=int, default=-1, help="report index (default: last)")
    args = ap.parse_args()

    with open(args.crash_log, encoding="utf-8", errors="replace") as fh:
        reports = parse_reports(fh.read())
    if not reports:
        sys.exit("error: no crash report with a Symbolication section found")
    report = reports[args.report]
    base = anchor_address(args.binary)
    # Return addresses point just past the call; step back one byte so the
    # lookup lands inside the calling instruction.
    addresses = [base + off - (1 if i > 0 else 0) for i, off in enumerate(report["frames"])]
    print(f"version {report['version']} ({report['target']}): {report['message']}")
    for i, sym in enumerate(symbolize(args.binary, addresses)):
        print(f"{i:3}: {sym}")


if __name__ == "__main__":
    main()
