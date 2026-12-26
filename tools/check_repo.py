#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
# Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
"""Checks that the files GitHub needs are really in the repository.

Dependabot's "github-actions" updater fails with
    /action.yml or /.github/workflows/<anything>.yml not found
when the workflow files are not on the default branch. The usual reasons are that the hidden
`.github` folder was skipped when the files were uploaded, that the folder ended up one level too
deep, or that the files are ignored by git.

Run it from the repository root before pushing:   python tools/check_repo.py
Needs only Python 3 (and git, when the folder is a git repository).
"""
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
problems = []


def need(path):
    if not (ROOT / path).is_file():
        problems.append(f"missing: {path}")


for f in ("Cargo.toml", "Cargo.lock", ".github/dependabot.yml"):
    need(f)
workflows = sorted(p for ext in ("yml", "yaml") for p in (ROOT / ".github" / "workflows").glob(f"*.{ext}"))
if not workflows:
    problems.append("missing: .github/workflows/*.yml (Dependabot and GitHub Actions need at least one)")

# In a git checkout the files must also be tracked, not just present on disk.
inside = subprocess.run(["git", "-C", str(ROOT), "rev-parse", "--show-toplevel"], capture_output=True, text=True)
if inside.returncode == 0:
    top = pathlib.Path(inside.stdout.strip()).resolve()
    if top != ROOT:
        problems.append(f"the git repository starts at {top}, not at {ROOT}: .github must sit in the repository root")
    else:
        tracked = set(subprocess.run(["git", "-C", str(ROOT), "ls-files"], capture_output=True, text=True).stdout.split("\n"))
        wanted = ["Cargo.toml", "Cargo.lock", ".github/dependabot.yml"] + [w.relative_to(ROOT).as_posix() for w in workflows]
        for f in wanted:
            if f not in tracked:
                ignored = subprocess.run(["git", "-C", str(ROOT), "check-ignore", "-q", f]).returncode == 0
                problems.append(f"not tracked by git{' (ignored by .gitignore)' if ignored else ' (run: git add -f ' + f + ')'}: {f}")

# Ownership files, and the two-line notice at the top of every source file.
for f in ("LICENSE", "NOTICE", "AUTHORS", "CITATION.cff", "CONTRIBUTING.md"):
    need(f)
if (ROOT / "LICENSE").is_file() and "MDO" not in (ROOT / "LICENSE").read_text(encoding="utf-8"):
    problems.append("LICENSE does not name the copyright holder (MDO)")
SPDX = "SPDX-License-Identifier: MIT"
checked = 0
for pattern in ("src/**/*.rs", "examples/*.rs", "build.rs", "tools/*.py", ".github/workflows/*.yml", "packaging/windows/*.iss"):
    for path in sorted(ROOT.glob(pattern)):
        head = "".join(path.read_text(encoding="utf-8").splitlines(True)[:4])
        checked += 1
        if SPDX not in head or "MDO" not in head:
            problems.append(f"missing licence header: {path.relative_to(ROOT).as_posix()}")

if problems:
    print("Repository layout problems:")
    for p in problems:
        print("  -", p)
    sys.exit(1)
print(f"OK: Cargo files, dependabot.yml and {len(workflows)} workflow file(s) are in place; licence header present in {checked} files.")
