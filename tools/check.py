"""Run the checks of CI locally; the pre-push hook runs this before every push.

Steps, in order, stopping at the first failure: rustfmt, clippy with warnings as errors,
ruff format and ruff check (pinned to the version CI uses), the comment rule of
`tools/check_comments.py`, then the Rust tests. The Rust release comes from
`rust-toolchain.toml`, so clippy here reports what clippy in CI reports.

Usage:
    python tools/check.py                 # everything, as before a push
    python tools/check.py --no-tests      # formatting and lints only
    python tools/check.py --fix           # let rustfmt and ruff fix what they can first
    python tools/check.py --install-hook  # make git run this before every push

`--install-hook` sets `core.hooksPath` to `.githooks` for the clone and its worktrees.
Exit code 1 when a step fails.
"""

from __future__ import annotations

import argparse
import shutil
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RUFF_VERSION = "0.16.9"


def ruff() -> list[str]:
    """The pinned ruff: through uv when available, else a ruff of the same version."""
    if shutil.which("uvx"):
        return ["uvx", f"ruff@{RUFF_VERSION}"]
    found = shutil.which("ruff")
    if found:
        version = subprocess.run(
            [found, "--version"], capture_output=True, text=True, check=False
        ).stdout
        if RUFF_VERSION in version:
            return [found]
    sys.exit(
        f"check: ruff {RUFF_VERSION} is needed: install uv or `pip install ruff=={RUFF_VERSION}`"
    )


def steps(fix: bool, tests: bool) -> list[tuple[str, list[str]]]:
    """The commands to run, each with a name."""
    ruff_cmd = ruff()
    plan: list[tuple[str, list[str]]] = []
    if fix:
        plan.append(("rustfmt (fix)", ["cargo", "fmt", "--all"]))
        plan.append(("ruff format (fix)", [*ruff_cmd, "format"]))
        plan.append(("ruff check (fix)", [*ruff_cmd, "check", "--fix"]))
    plan += [
        ("rustfmt", ["cargo", "fmt", "--all", "--check"]),
        (
            "clippy",
            [
                "cargo",
                "clippy",
                "--workspace",
                "--all-targets",
                "--all-features",
                "--",
                "-D",
                "warnings",
            ],
        ),
        ("ruff format", [*ruff_cmd, "format", "--check"]),
        ("ruff check", [*ruff_cmd, "check"]),
        ("comments", [sys.executable, str(ROOT / "tools" / "check_comments.py"), str(ROOT)]),
    ]
    if tests:
        plan.append(("tests", ["cargo", "test", "--workspace", "--all-features"]))
    return plan


def install_hook() -> int:
    """Point git at the hooks of the repository."""
    subprocess.run(["git", "config", "core.hooksPath", ".githooks"], cwd=ROOT, check=True)
    print("check: git now runs tools/check.py before every push (core.hooksPath = .githooks)")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--no-tests", action="store_true", help="skip the Rust tests")
    parser.add_argument("--fix", action="store_true", help="format and fix before checking")
    parser.add_argument("--install-hook", action="store_true", help="install the pre-push hook")
    args = parser.parse_args()
    if args.install_hook:
        return install_hook()
    for name, command in steps(args.fix, not args.no_tests):
        print(f"check: {name}", flush=True)
        start = time.monotonic()
        if subprocess.run(command, cwd=ROOT, check=False).returncode != 0:
            print(f"check: FAILED at {name}; fix it before pushing", file=sys.stderr)
            return 1
        print(f"check: {name} ok ({time.monotonic() - start:.0f} s)", flush=True)
    print("check: all passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
