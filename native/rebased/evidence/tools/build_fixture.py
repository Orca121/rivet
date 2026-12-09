"""Build a deterministic Git repository for a performance baseline.

The builder writes a fixed commit stream through `git fast-import`. Every
commit has a fixed author, committer, timestamp and message. The work tree
ends with one modified file and one untracked file, so the Changes view has
entries. The script writes a manifest with the values that the guide requires.

Usage:
    python build_fixture.py --commits 1000 --files 10000 --out <path>
    python build_fixture.py --commits 1000000 --files 100000 --refs 5000 --out <path>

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
CHUNK = 1 << 20


def run(args: list[str], cwd: Path, stdin: bytes | None = None) -> bytes:
    result = subprocess.run(args, cwd=cwd, input=stdin, capture_output=True)
    if result.returncode != 0:
        sys.stderr.write(result.stderr.decode("utf-8", "replace"))
        raise SystemExit(f"command failed: {' '.join(args)}")
    return result.stdout


def file_path(index: int) -> str:
    """Keep the tree shallow: 1,000 files per directory."""
    return f"dir-{index // 1000:03d}/file-{index:06d}.txt"


def write_fixture(out: Path, commits: int, files: int) -> None:
    process = subprocess.Popen(["git", "fast-import", "--quiet"], cwd=out, stdin=subprocess.PIPE)
    assert process.stdin is not None
    buffer: list[bytes] = []
    size = 0

    def emit(data: bytes) -> None:
        nonlocal size
        buffer.append(data)
        size += len(data)
        if size >= CHUNK:
            process.stdin.write(b"".join(buffer))
            buffer.clear()
            size = 0

    body = b"line 0\n"
    emit(b"blob\nmark :1\ndata %d\n" % len(body) + body + b"\n")
    message = b"initial\n"
    emit(b"commit refs/heads/main\nmark :2\n")
    emit(f"author Bench <bench@example.invalid> {BASE_TIME} +0000\n".encode())
    emit(f"committer Bench <bench@example.invalid> {BASE_TIME} +0000\n".encode())
    emit(f"data {len(message)}\n".encode() + message)
    for index in range(files):
        emit(f"M 100644 :1 {file_path(index)}\n".encode())
    emit(b"\n")

    for index in range(1, commits):
        time = BASE_TIME + index * 60
        message = f"commit {index:07d}\n".encode()
        emit(f"commit refs/heads/main\nmark :{index + 2}\n".encode())
        emit(f"author Bench <bench@example.invalid> {time} +0000\n".encode())
        emit(f"committer Bench <bench@example.invalid> {time} +0000\n".encode())
        emit(f"data {len(message)}\n".encode() + message)
        emit(f"from :{index + 1}\n".encode())
        emit(f"M 100644 :1 {file_path(index % files)}\n".encode())
        emit(b"\n")

    process.stdin.write(b"".join(buffer))
    process.stdin.close()
    if process.wait() != 0:
        raise SystemExit("git fast-import failed")


def add_refs(out: Path, count: int) -> None:
    if count <= 0:
        return
    lines = []
    for index in range(count):
        lines.append(f"create refs/heads/bench-{index:04d} HEAD\n")
    run(["git", "update-ref", "--stdin"], out, "".join(lines).encode())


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
    parser.add_argument("--files", type=int, default=40)
    parser.add_argument("--refs", type=int, default=0)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()

    out = args.out.resolve()
    if out.exists():
        shutil.rmtree(out)
    out.mkdir(parents=True)
    run(["git", "init", "-q", "-b", "main"], out)
    write_fixture(out, args.commits, args.files)
    run(["git", "reset", "-q", "--hard", "main"], out)
    add_refs(out, args.refs)

    (out / "file-000000.txt").write_text("changed in the work tree\n", encoding="utf-8")
    (out / "untracked.txt").write_text("untracked\n", encoding="utf-8")

    git = out / ".git"
    head = run(["git", "rev-parse", "HEAD"], out).decode().strip()
    counts = run(["git", "count-objects", "-v"], out).decode().strip().splitlines()
    manifest = {
        "commits": args.commits,
        "files": args.files,
        "refs": args.refs,
        "head": head,
        "tree": run(["git", "rev-parse", "HEAD^{tree}"], out).decode().strip(),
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
