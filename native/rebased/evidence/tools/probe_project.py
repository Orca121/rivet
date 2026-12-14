"""Test the Project dock with a private repository and a legacy dock layout."""

import ctypes
from ctypes import wintypes
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import time

from PIL import Image, ImageChops

from probe_dock import capture, window_for
from probe_workspace import click, drag, key


def setup(root, env):
    repo = root / "project-sample"
    repo.mkdir()

    def git(*args):
        return subprocess.check_output(["git", *args], cwd=repo, env=env)

    git("init", "-b", "main")
    for name, value in (("user.name", "Fixture"), ("user.email", "test@example.invalid"),
                        ("core.autocrlf", "false"), ("commit.gpgsign", "false"),
                        ("core.hooksPath", str(root / "no-hooks"))):
        git("config", name, value)
    for folder in ["src", "src/nested", "docs"]:
        (repo / folder).mkdir()
    (repo / "README.md").write_bytes(b"# Repository sample\n")
    (repo / "docs/notes.md").write_bytes(b"# Getting started\n")
    (repo / "src/nested/theme.rs").write_bytes(b"pub const ROW: usize = 24;\n")
    (repo / "src/main.rs").write_bytes(b'fn main() {\n    println!("hello");\n}\n')
    git("add", ".")
    git("commit", "-m", "Create the example project")
    (repo / "src/main.rs").write_bytes(
        b'fn main() {\n    println!("hello");\n}\n\n' +
        b"".join(f"// Line {n} of the file preview\n".encode() for n in range(180)))
    (repo / "src/local.txt").write_bytes(b"untracked\n")
    (repo / "binary.dat").write_bytes(b"\0abcd")

    def state():
        return [hashlib.sha256(git(*cmd)).hexdigest() for cmd in (
            ["rev-parse", "HEAD"], ["ls-files", "--stage"], ["status", "--porcelain"], ["diff"])]

    return repo, state, git("rev-parse", "HEAD").decode().strip()


def legacy_layout():
    def tabs(*names):
        return dict(panel_name="TabPanel", children=[
            dict(panel_name="Rivet" + name, children=[], info={"panel": None}) for name in names
        ], info=dict(tabs=dict(active_index=0)))

    return dict(version=1,
                center=dict(panel_name="StackPanel", children=[tabs("Log", "Diff")],
                            info=dict(stack=dict(sizes=[980], axis=0))),
                left_dock=dict(panel=tabs("Commit"), placement="left", size=380, open=False),
                bottom_dock=dict(panel=tabs("Console"), placement="bottom", size=310, open=False))


def exercise(exe, out, theme, root):
    config = root / "settings.txt"
    config.write_text(f"theme={theme}\nenable_indexing=false\nlog_in_editor=true\n")
    dock = config.with_suffix(".editor.dock.json")
    dock.write_text(json.dumps(legacy_layout()))
    env = dict(os.environ, REBASED_CONFIG=str(config), REBASED_START="log",
               GIT_OPTIONAL_LOCKS="0", GIT_AUTHOR_DATE="2023-11-15T12:00:00Z",
               GIT_COMMITTER_DATE="2023-11-15T12:00:00Z")
    for name in ("REBASED_TERMINAL_COMMAND", "REBASED_PANIC_ON_START", "REBASED_REPO",
                 "GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR"):
        env.pop(name, None)
    repo, state, head = setup(root, env)
    before = state()
    manifest = dict(head=head, files={str(f.relative_to(repo).as_posix()): hashlib.sha256(f.read_bytes()).hexdigest()
                                    for f in repo.rglob("*") if ".git" not in f.parts and f.is_file()})
    (out / "project-sample.manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", newline="\n")
    user = ctypes.windll.user32
    process = subprocess.Popen([exe, repo], env=env)
    hwnd = None
    result = dict(theme=theme, head=head, manifest="project-sample.manifest.json")
    try:
        for _ in range(250):
            hwnd = window_for(process.pid)
            if hwnd or process.poll() is not None:
                break
            time.sleep(0.1)
        if not hwnd:
            raise RuntimeError("No Project test window")
        user.ShowWindow(hwnd, 3)
        time.sleep(2.5)
        rect = wintypes.RECT()
        user.GetClientRect(hwnd, ctypes.byref(rect))
        scale = user.GetDpiForWindow(hwnd) / 96
        result["client"] = [rect.right, rect.bottom]
        result["dpi"] = scale * 96

        def frame(name):
            if window_for(process.pid) != hwnd or user.IsHungAppWindow(hwnd):
                raise RuntimeError("The Project window stopped responding")
            for attempt in range(3):
                try:
                    capture(hwnd, out / (name + ".png"), process.pid)
                    break
                except subprocess.CalledProcessError:
                    if attempt == 2 or window_for(process.pid) != hwnd:
                        raise
                    time.sleep(0.5)
            return json.loads(dock.read_bytes())

        def delta(a, b, bounds):
            region = tuple(round(i * scale) for i in bounds)
            with Image.open(out / (a + ".png")) as x, Image.open(out / (b + ".png")) as y:
                return sum(ImageChops.difference(x.crop(region), y.crop(region)).convert("L").histogram()[20:])

        def active(state, side):
            group = state["center"]["children"][0] if side == "center" else state[side]["panel"]
            return group["children"][group["info"]["tabs"]["active_index"]]["panel_name"]

        frame("start")
        click(hwnd, 20, 112)
        opened = frame("tree")
        if active(opened, "left_dock") != "RivetProject" or opened["left_dock"]["size"] != 380:
            raise RuntimeError(f"Failed to upgrade existing layout {opened}")
        key(hwnd, 0x28)
        key(hwnd, 0x28)
        key(hwnd, 0x27)
        frame("expanded")
        key(hwnd, 0x27)
        key(hwnd, 0x28)
        key(hwnd, 0x28)
        key(hwnd, 0x0D)
        opened = frame("source")
        if active(opened, "center") != "RivetFile" or active(opened, "left_dock") != "RivetProject":
            raise RuntimeError(f"Enter did not open the file {opened}")
        key(hwnd, 0x22)
        key(hwnd, 0x22)
        frame("paged")
        key(hwnd, 0x1B)
        key(hwnd, 0x25)
        key(hwnd, 0x25)
        frame("collapsed")
        click(hwnd, 140, 148, twice=True)
        frame("reopened")
        click(hwnd, 146, 196, twice=True)
        frame("local")
        click(hwnd, 20, 112)
        hidden = frame("hidden")
        if hidden["left_dock"]["open"] or active(hidden, "center") != "RivetFile":
            raise RuntimeError("Hiding Project hid the editor")
        click(hwnd, 20, 112)
        drag(hwnd, (418, 310), (469, 310))
        resized = frame("resized")
        result["width"] = resized["left_dock"]["size"]
        tree = (52, 204, 300, 295)
        editor = (430, 120, 800, 600)
        result.update(expand=delta("tree", "expanded", tree), collapse=delta("paged", "collapsed", tree),
                      reopen=delta("collapsed", "reopened", tree), scroll=delta("source", "paged", editor),
                      open_other=delta("paged", "local", editor))
        print(result, flush=True)
        if min(result[k] for k in ("expand", "collapse", "reopen", "scroll", "open_other")) < 100 * scale:
            raise RuntimeError("A Project action had no visible effect")
        if result["width"] < 410:
            raise RuntimeError("Project did not resize")
    finally:
        if hwnd and window_for(process.pid) == hwnd:
            user.PostMessageW(hwnd, 0x10, 0, 0)
        try:
            process.wait(timeout=15)
        except subprocess.TimeoutExpired:
            process.terminate()
            process.wait()
            raise
    if process.returncode or state() != before:
        raise RuntimeError("Project process failed or changed the repository")
    result["unchanged"] = True
    return result


if __name__ == "__main__":
    ctypes.windll.user32.SetProcessDPIAware()
    exe, out, theme = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve(), sys.argv[3]
    out.mkdir(parents=True)
    with TemporaryDirectory() as folder:
        report = exercise(exe, out, theme, Path(folder))
    report["executable_sha256"] = hashlib.sha256(exe.read_bytes()).hexdigest()
    report["git"] = subprocess.check_output(["git", "--version"], text=True, env=dict(os.environ, GIT_OPTIONAL_LOCKS="0")).strip()
    (out / "capture.json").write_text(json.dumps(report, indent=2) + "\n", newline="\n")
