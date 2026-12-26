"""Check both Git file menus in the disposable project-sample repository."""
import ctypes
import subprocess
import time

from PIL import Image
from probe_workspace import click, key


def exercise_files(repo, env, out, hwnd, scale, frame, state, report):
    user = ctypes.windll.user32
    binary = repo / "binary.dat"
    local = repo / "src/local.txt"
    readme = repo / "README.md"

    def git(*args):
        return subprocess.check_output(["git", *args], cwd=repo, env=env)

    def menu(y, offset, row, name):
        point = round(157 * scale) | (round(y * scale) << 16)
        for message, pressed in ((0x200, 0), (0x204, 2), (0x205, 0)):
            user.PostMessageW(hwnd, message, pressed, point)
        time.sleep(0.75)
        frame(name + "-menu")
        top = y + offset
        user.PostMessageW(hwnd, 0x200, 0, round(240 * scale) | (round(top * scale) << 16))
        time.sleep(0.85)
        frame(name + "-actions")
        click(hwnd, 416, top + (0, 24, 48, 78)[row])
        return primary(name)

    def primary(name):
        for _ in range(12):
            time.sleep(0.5)
            frame(name)
            with Image.open(out / (name + ".png")) as shot:
                rows = [y for y in range(445, 630)
                        if shot.getpixel((round(839 * scale), round(y * scale)))[:3] == (56, 113, 225)]
                if len(rows) >= 11:
                    return rows[0] + 6
        raise RuntimeError("Missing file action confirmation in " + name)

    def confirm(y, name, check):
        click(hwnd, 839, y)
        for _ in range(25):
            time.sleep(0.5)
            if check():
                time.sleep(1)
                frame(name)
                return
        frame(name + "-error")
        raise RuntimeError("Unexpected repository state after " + name)

    initial = state()
    click(hwnd, 61, 183)
    frame("unversioned")
    menu(207, 207, 0, "cancel")
    key(hwnd, 0x1B)
    if state() != initial:
        raise RuntimeError("Cancelled Add changed the repository")
    y = menu(207, 207, 0, "add")
    confirm(y, "added", lambda: git("ls-files", "--", "binary.dat") == b"binary.dat\n")
    if git("show", ":binary.dat") != b"\0abcd":
        raise RuntimeError("Staged binary did not match its source")
    click(hwnd, 20, 112)
    frame("project")
    y = menu(172, 147, 3, "untrack")
    confirm(y, "kept", lambda: not git("ls-files", "--", "binary.dat"))
    if state() != initial or binary.read_bytes() != b"\0abcd":
        raise RuntimeError("Remove from Git did not keep the local copy")
    y = menu(196, 147, 3, "remove")
    key(hwnd, 0x20)
    y = primary("delete")
    confirm(y, "removed", lambda: not readme.exists())
    if git("diff", "--cached", "--name-status") != b"D\tREADME.md\n":
        raise RuntimeError("Delete changed unrelated entries")
    y = menu(172, 147, 2, "exclude")
    confirm(y, "excluded", lambda: b"/binary.dat" in (repo / ".git/info/exclude").read_bytes())
    click(hwnd, 140, 148, twice=True)
    frame("expanded")
    y = menu(196, 147, 1, "ignore")
    confirm(y, "ignored", lambda: (repo / ".gitignore").exists())
    if (repo / ".gitignore").read_bytes() != b"/src/local.txt\n":
        raise RuntimeError("Unexpected shared rule")
    if git("check-ignore", "--", "binary.dat", "src/local.txt").splitlines() != [b"binary.dat", b"src/local.txt"]:
        raise RuntimeError("Git did not apply both ignore rules")
    if local.read_bytes() != b"untracked\n" or binary.read_bytes() != b"\0abcd":
        raise RuntimeError("An ignored file changed")
    report.update(cancel=True, binary_staged=True, kept_local=True, deleted_tracked=True,
                  local_exclude=True, shared_ignore=True, ignored_bytes_unchanged=True)
