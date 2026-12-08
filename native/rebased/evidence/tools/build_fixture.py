"""Build a deterministic Git repository for a performance baseline.

The builder writes a fixed commit stream through `git fast-import`. Every
commit has a fixed author, committer, timestamp and message. The work tree
ends with one modified file and one untracked file, so the Changes view has
entries. The script writes a manifest with the values that the guide requires.

Usage:
    python build_fixture.py --commits 2000 --out <path>

The script removes and recreates the output directory.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

BASE_TIME = 1_700_000_000
FILES = 40


def run(args: list[str], cwd: Path, stdin: bytes | None = None) -> bytes:
    result = subprocess.run(args, cwd=cwd, input=stdin, capture_output=True)
    if result.returncode != 0:
        sys.stderr.write(result.stderr.decode("utf-8", "replace"))
        raise SystemExit(f"command failed: {' '.join(args)}")
    return result.stdout


def commit_stream(commits: int) -> bytes:
    parts: list[bytes] = []
    for index in range(commits):
        file_index = index % FILES
        time = BASE_TIME + index * 60
        body = f"line {index}\n".encode()
        message = f"commit {index:07d}\n".encode()
        parts.append(b"blob\n")
        parts.append(f"mark :{index * 2 + 1}\n".encode())
        parts.append(f"data {len(body)}\n".encode())
        parts.append(body)
        parts.append(b"\n")
        parts.append(b"commit refs/heads/main\n")
        parts.append(f"mark :{index * 2 + 2}\n".encode())
        parts.append(f"author Bench <bench@example.invalid> {time} +0000\n".encode())
        parts.append(f"committer Bench <bench@example.invalid> {time} +0000\n".encode())
        parts.append(f"data {len(message)}\n".encode())
        parts.append(message)
        if index:
            parts.append(f"from :{index * 2}\n".encode())
        parts.append(f"M 100644 :{index * 2 + 1} file-{file_index:02d}.txt\n".encode())
        parts.append(b"\n")
    return b"".join(parts)


def git_dir_bytes(path: Path) -> int:
    total = 0
    for root, _dirs, names in os.walk(path):
        for name in names:
            total += (Path(root) / name).stat().st_size
    return total


def tree_hash(path: Path) -> str:
    digest = hashlib.sha256()
    for root, dirs, names in os.walk(path):
        dirs[:] = sorted(name for name in dirs if name != ".git")
        for name in sorted(names):
            file = Path(root) / name
            digest.update(file.relative_to(path).as_posix().encode())
            digest.update(b"\0")
            digest.update(file.read_bytes())
    return digest.hexdigest()


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--commits", type=int, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()

    out = args.out.resolve()
    if out.exists():
        shutil.rmtree(out)
    out.mkdir(parents=True)
    run(["git", "init", "-q", "-b", "main"], out)
    run(["git", "fast-import", "--quiet"], out, commit_stream(args.commits))
    run(["git", "reset", "-q", "--hard", "main"], out)

    (out / "file-00.txt").write_text("changed in the work tree\n", encoding="utf-8")
    (out / "untracked.txt").write_text("untracked\n", encoding="utf-8")

    git = out / ".git"
    head = run(["git", "rev-parse", "HEAD"], out).decode().strip()
    counts = run(["git", "count-objects", "-v"], out).decode().strip().splitlines()
    manifest = {
        "commits": args.commits,
        "head": head,
        "tree": run(["git", "rev-parse", "HEAD^{tree}"], out).decode().strip(),
        "refs": run(["git", "show-ref"], out).decode().strip(),
        "count_objects": dict(line.split(": ") for line in counts),
        "git_dir_bytes": git_dir_bytes(git),
        "commit_graph": (git / "objects/info/commit-graph").exists(),
        "gc_log": (git / "gc.log").exists(),
        "work_tree_sha256": tree_hash(out),
        "git_version": run(["git", "--version"], out).decode().strip(),
    }
    (out.parent / f"{out.name}.manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(manifest, indent=2))


if __name__ == "__main__":
    main()
