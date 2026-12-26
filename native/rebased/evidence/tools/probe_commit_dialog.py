"""Check both commit modes in the disposable project-sample repository."""
import subprocess
import time

from PIL import Image
from probe_workspace import click, key


def exercise_commit(repo, env, out, hwnd, scale, iteration, frame, type_text, settings, state, report):
    def git(*args):
        return subprocess.check_output(["git", *args], cwd=repo, env=env)

    def expect(name, modal):
        for _ in range(12):
            frame(name)
            with Image.open(out / (name + ".png")) as shot:
                box = (748, 726, 850, 762) if modal else (52, 777, 191, 816)
                pixels = shot.crop(tuple(round(v * scale) for v in box)).convert("RGB")
                active = ((56, 113, 225), (75, 128, 230))
                if sum(n for n, c in pixels.getcolors(500000) if c in active) > 850 * scale**2:
                    return
            time.sleep(0.5)
        raise RuntimeError("Missing active Commit button in " + name)

    def has_error(name):
        with Image.open(out / (name + ".png")) as shot:
            box = tuple(round(v * scale) for v in (349, 652, 749, 730))
            colors = shot.crop(box).convert("RGB").getcolors(500000)
            return sum(n for n, (r, g, b) in colors if r > 165 and g < 135 and b < 135) > 20 * scale**2

    before = state()
    if not iteration:
        click(hwnd, 373, 800)
        frame("settings")
        click(hwnd, 544, 399)
        frame("opt-in")
        if settings().get("commit_dialog") == "true":
            raise RuntimeError("The draft setting took effect before OK")
        click(hwnd, 946, 748)
        expect("launcher", False)
        if settings().get("commit_dialog") != "true" or state() != before:
            raise RuntimeError("The Commit preference did not apply cleanly")
        return

    if settings().get("commit_dialog") != "true":
        raise RuntimeError("The Commit preference was lost on restart")
    click(hwnd, 105, 800)
    type_text("Dialog draft")
    expect("draft", True)
    key(hwnd, 0x1B)
    expect("cancelled", False)
    if state() != before:
        raise RuntimeError("Escape changed the repository")
    click(hwnd, 105, 800)
    expect("reopened", True)
    click(hwnd, 795, 745)
    time.sleep(1)
    expect("rejected", True)
    if state() != before or not has_error("rejected"):
        raise RuntimeError("The empty index did not produce an inline error")
    click(hwnd, 402, 203)
    for _ in range(12):
        expect("included", True)
        if not has_error("included"):
            break
        time.sleep(0.5)
    if git("diff", "--cached", "--name-only").splitlines() != [b"src/main.rs"]:
        raise RuntimeError("The dialog did not include exactly src/main.rs")
    if has_error("included"):
        raise RuntimeError("The empty index error did not clear")
    staged = state()
    click(hwnd, 1015, 745)
    expect("kept-index", False)
    if state() != staged:
        raise RuntimeError("Cancel reset the staged file")
    click(hwnd, 105, 800)
    expect("retry", True)
    click(hwnd, 795, 745)
    for _ in range(24):
        if state()[0] != before[0]:
            break
        time.sleep(0.25)
    time.sleep(1)
    expect("committed", False)
    if git("rev-parse", "HEAD^").decode().strip() != report["head"]:
        raise RuntimeError("The parent changed or the dialog submitted twice")
    if git("log", "-1", "--format=%B").strip() != b"Dialog draft":
        raise RuntimeError("The draft changed after cancellation or rejection")
    if git("show", "HEAD:src/main.rs") != (repo / "src/main.rs").read_bytes():
        raise RuntimeError("The committed bytes differ from the file")
    if git("diff", "HEAD") or git("diff", "--cached"):
        raise RuntimeError("Unexpected tracked changes after commit")
    if git("diff-tree", "--no-commit-id", "--name-only", "-r", "HEAD").splitlines() != [b"src/main.rs"]:
        raise RuntimeError("The commit contains another file")
    if (repo / "binary.dat").read_bytes() != b"\0abcd" or (repo / "src/local.txt").read_bytes() != b"untracked\n":
        raise RuntimeError("An unrelated file changed")
    final = state()
    click(hwnd, 373, 800)
    click(hwnd, 544, 399)
    click(hwnd, 946, 748)
    frame("tool-window")
    if settings().get("commit_dialog") != "false" or state() != final:
        raise RuntimeError("The Commit tool window did not return cleanly")
    report.update(restarted=True, cancelled=True, empty_index_rejected=True, draft_preserved=True,
                  selection_preserved=True, returned_to_tool_window=True, unrelated_files_unchanged=True,
                  committed_head=git("rev-parse", "HEAD").decode().strip(), committed_path="src/main.rs")
