"""Check the Commit editor against a disposable Windows fixture."""

import ctypes
from ctypes import wintypes
import subprocess
import time

from PIL import Image, ImageChops

from probe_dock import capture, window_for
from probe_workspace import click, key


def run_commit(hwnd, pid, out, repo, env):
    user = ctypes.windll.user32
    scale = user.GetDpiForWindow(hwnd) / 96
    rect = wintypes.RECT()
    user.GetClientRect(hwnd, ctypes.byref(rect))
    height = rect.bottom / scale

    def state():
        return tuple(subprocess.check_output(["git", *cmd], cwd=repo, env=env) for cmd in (
            ["rev-parse", "HEAD"], ["ls-files", "--stage"], ["status", "--porcelain"]))

    def record(label):
        if window_for(pid) != hwnd or user.IsHungAppWindow(hwnd):
            raise RuntimeError("Commit window stopped responding")
        path = out / (label + ".png")
        capture(hwnd, path, pid)
        with Image.open(path) as image:
            return image.crop(tuple(round(n * scale) for n in (52, height - 284, 278, height - 210)))

    def type_line(line):
        for char in line:
            user.PostMessageW(hwnd, 0x102, ord(char), 1)
        time.sleep(0.6)

    def delta(a, b):
        return sum(ImageChops.difference(a, b).convert("L").histogram()[30:])

    before = state()
    key(hwnd, 0x36)
    empty = record("empty")
    type_line("Adjust the Log toolbar")
    title = record("title")
    key(hwnd, 0x0D)
    type_line("Keep branch names visible")
    body = record("body")
    click(hwnd, 64, height - 308)
    amend = record("amend")
    click(hwnd, 64, height - 308)
    restored = record("restored")
    checks = dict(title=delta(empty, title), body=delta(title, body),
                  amendment=delta(body, amend), restored=delta(body, restored), unchanged=before == state())
    print(checks)
    if not checks["unchanged"] or min(checks["title"], checks["body"], checks["amendment"]) < 150 * scale:
        raise RuntimeError("Commit editor failed to change or modified the repository")
    if checks["restored"] > 100 * scale:
        raise RuntimeError("Canceling amendment did not restore the draft")
    return checks
