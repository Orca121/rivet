"""Check Rivet's project picker on Windows. All projects and settings are disposable."""
import ctypes
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
from contextlib import contextmanager

from PIL import Image, ImageChops

from probe_dock import capture, window_for
from probe_project import setup
from probe_workspace import click, key


@contextmanager
def launch(exe, args, env, out):
    user = ctypes.windll.user32
    process = subprocess.Popen([exe, *args], env=env)
    hwnd = None
    try:
        for _ in range(260):
            hwnd = window_for(process.pid)
            if hwnd or process.poll() is not None:
                break
            time.sleep(0.1)
        if not hwnd:
            raise RuntimeError("Missing project picker")
        user.ShowWindow(hwnd, 3)
        time.sleep(2)
        if user.GetDpiForWindow(hwnd) != 192:
            raise RuntimeError("Expected 192 DPI")

        def owner():
            if window_for(process.pid) != hwnd or user.IsHungAppWindow(hwnd):
                raise RuntimeError("Unexpected test window")

        def put(text):
            owner()
            for ch in text:
                user.PostMessageW(hwnd, 0x102, ord(ch), 1)
            time.sleep(0.55)

        def shot(name):
            for attempt in range(4):
                owner()
                try:
                    capture(hwnd, out / f"{name}.png", process.pid)
                    break
                except (subprocess.CalledProcessError, RuntimeError):
                    if attempt == 3:
                        raise
                    if user.IsIconic(hwnd):
                        user.ShowWindow(hwnd, 4)
                    user.InvalidateRect(hwnd, None, False)
                    time.sleep(0.4)
            with Image.open(out / f"{name}.png") as frame:
                if frame.size != (2880, 1704):
                    raise RuntimeError("Unexpected client size")
            print(name, flush=True)

        yield hwnd, put, shot
    finally:
        if hwnd and window_for(process.pid) == hwnd:
            user.PostMessageW(hwnd, 0x10, 0, 0)
        try:
            process.wait(timeout=15)
        except subprocess.TimeoutExpired:
            process.terminate()
            process.wait()
            raise
    if process.returncode:
        raise RuntimeError(f"Unexpected exit {process.returncode}")


def changed(out, first, second, box):
    rect = tuple(2 * n for n in box)
    with Image.open(out / f"{first}.png") as a, Image.open(out / f"{second}.png") as b:
        delta = ImageChops.difference(a.crop(rect), b.crop(rect)).convert("L")
        return sum(delta.histogram()[16:])


def compare_layout(out):
    reference = Path(__file__).resolve().parents[1] / "screenshots/original-ui/01-welcome.png"
    checks = [
        ("title", (740, 0), (0, 1), 90, "26282c"),
        ("rail", (0, 131), (1, 0), 240, "26282c"),
        ("projects", (22, 115), (0, 1), 56, "2a4371"),
        ("divider", (231, 109), (1, 0), 1209, "33353b"),
        ("buttons", (1100, 69), (1, 0), 340, "40434a"),
        ("open", (1242, 54), (0, 1), 50, "40434a"),
    ]
    with Image.open(reference) as original, Image.open(out / "projects.png") as native:
        samples = []
        for name, (x, y), (dx, dy), count, color in checks:
            def positions(frame):
                return [i for i in range(count) if bytes(frame.getpixel(
                    (2 * (x + dx * i) + 1, 2 * (y + dy * i) + 1))[:3]).hex() == color]

            expected, actual = positions(original), positions(native)
            if not expected or expected != actual:
                raise RuntimeError(f"{name} mismatch {expected[:8]} vs {actual[:8]}")
            samples.append(name)
    return samples


def exercise(exe, out, root):
    config = root / "settings.txt"
    env = dict(os.environ, REBASED_CONFIG=str(config), GIT_OPTIONAL_LOCKS="0",
               GIT_AUTHOR_DATE="2023-11-15T12:00:00Z", GIT_COMMITTER_DATE="2023-11-15T12:00:00Z")
    for name in ("REBASED_TERMINAL_COMMAND", "REBASED_PANIC_ON_START", "REBASED_REPO", "REBASED_START",
                 "GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR", "REBASED_FIXTURE"):
        env.pop(name, None)
    repo, state, head = setup(root, env)
    before = state()
    second = root / "example-第二"
    subprocess.run(["git", "init", "--quiet", "-b", "dev", second], env=env, check=True)
    initial = (f"schema_version=1\ntheme=dark\nenable_indexing=false\nlog_in_editor=true\n"
               f"path_variable=WORK={root}\nrecent={second}\nrecent={repo}\n")
    config.write_text(initial, encoding="utf8")
    def options():
        return config.read_text(encoding="utf8").splitlines()

    def workspace(shot, name):
        for _ in range(18):
            time.sleep(0.6)
            shot(name)
            with Image.open(out / f"{name}.png") as image:
                area = image.crop((0, 84, 80, 244)).convert("RGB")
                if dict((color, n) for n, color in area.getcolors(12800)).get((56, 113, 225), 0) > 500:
                    return
        raise RuntimeError(f"The workspace did not open in {name}")

    with launch(exe, ["--welcome"], env, out) as (hwnd, put, shot):
        shot("projects")
        click(hwnd, 385, 77)
        put("sample")
        shot("filtered")
        if changed(out, "projects", "filtered", (250, 185, 795, 275)) < 500:
            raise RuntimeError("The search did not filter the project rows")
        key(hwnd, 0x28)
        key(hwnd, 0x0D)
        shot("trust")
        key(hwnd, 0x1B)
        shot("cancel")
        if changed(out, "trust", "cancel", (450, 335, 975, 530)) < 3000:
            raise RuntimeError("Trust prompt did not close")
        if "trusted_location=" + str(repo) in options():
            raise RuntimeError("Cancelled trust was saved")
        click(hwnd, 78, 157)
        shot("customize")
        key(hwnd, 0x1B)
        click(hwnd, 1235, 77)
        shot("open")
        put("$WORK$/missing")
        key(hwnd, 0x0D)
        shot("missing")
        key(hwnd, 0x1B)
        click(hwnd, 1235, 77)
        put("$WORK$/project-sample")
        key(hwnd, 0x0D)
        shot("trust-path")
        click(hwnd, 512, 456)
        shot("remember")
        key(hwnd, 0x0D)
        workspace(shot, "opened")
        if "trusted_location=" + str(repo) not in options():
            raise RuntimeError("The selected location was not saved")
        if next(s for s in options() if s.startswith("recent=")) != f"recent={repo}":
            raise RuntimeError("The requested project did not open")
    with launch(exe, ["--welcome"], env, out) as (hwnd, put, shot):
        click(hwnd, 382, 144)
        workspace(shot, "trusted-restart")
        if changed(out, "opened", "trusted-restart", (450, 340, 985, 535)) > 900:
            raise RuntimeError("Trusted location did not restore")
    with launch(exe, ["--welcome"], env, out) as (hwnd, put, shot):
        click(hwnd, 1146, 75)
        shot("new")
        put("$WORK$/project-sample")
        key(hwnd, 0x0D)
        shot("nonempty")
        key(hwnd, 0x1B)
        click(hwnd, 1146, 75)
        put("$WORK$/new 项目")
        key(hwnd, 0x0D)
        workspace(shot, "created")
        if not (root / "new 项目/.git/HEAD").is_file():
            raise RuntimeError("New Project did not create a Git work tree")
    with launch(exe, ["--welcome"], env, out) as (hwnd, put, shot):
        click(hwnd, 1355, 75)
        shot("clone")
        put(repo.as_uri())
        click(hwnd, 698, 422)
        put("$WORK$/copy")
        shot("clone-values")
        key(hwnd, 0x0D)
        copy = root / "copy"
        for _ in range(30):
            if (copy / "README.md").exists():
                break
            time.sleep(0.3)
        time.sleep(0.65)
        shot("cloned")
        if not (copy / ".git/HEAD").is_file():
            raise RuntimeError("Clone destination was not created")
        if subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=copy, env=env).decode().strip() != head:
            raise RuntimeError("The local clone has a different revision")
        key(hwnd, 0x1B)
    if before != state():
        raise RuntimeError("Welcome actions modified the source work tree")
    return dict(head=head, layout=compare_layout(out), dpi=192, client=[2880, 1704], filtered=True, trust_cancel=True,
                trusted_restart=True, macro_open=True, new_project=True, local_clone=True, unchanged=True)


if __name__ == "__main__":
    ctypes.windll.user32.SetProcessDPIAware()
    exe = Path(sys.argv[1]).resolve()
    dest = Path(sys.argv[2]).resolve()
    dest.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(dir=dest) as folder:
        result = exercise(exe, dest, Path(folder))
    result["release_sha256"] = hashlib.sha256(exe.read_bytes()).hexdigest()
    (dest / "result.json").write_text(json.dumps(result, indent=2) + "\n", newline="\n")
    print(result)
