"""Exercise Diff inclusion through Windows and compare every index version with Git."""
import hashlib
import subprocess
import time

from PIL import Image

from probe_diff_workspace import main
from probe_workspace import click, drag, key


def inclusion(repo, env, hwnd, record, wheel, option):
    def git(*args):
        return subprocess.check_output(["git", *args], cwd=repo, env=env)

    old = git("show", "HEAD:display.ini")
    other = git("show", ":toolbar.ini")
    new = (repo / "display.ini").read_bytes()
    first = old.replace(b"column_02 = visible", b"column_02 = active")
    second = old.replace(b"column_24 = visible", b"column_24 = off\nnotice = new")
    both = second.replace(b"column_02 = visible", b"column_02 = active")
    checks = {}

    def text_area(path):
        with Image.open(path) as image:
            scale = image.width / 1440
            crop = image.crop(tuple(round(n * scale) for n in (984, 156, 1320, 740)))
            return hashlib.sha256(crop.tobytes()).hexdigest()

    def toggle(name, expected, x=None, y=None):
        if x is None:
            key(hwnd, 0x72)
        else:
            click(hwnd, x, y)
        deadline = time.monotonic() + 12
        while git("show", ":display.ini") != expected:
            if time.monotonic() > deadline:
                record(name + "-failure")
                raise RuntimeError(f"Index mismatch after {name}")
            time.sleep(0.16)
        wheel(1190, 328, n=0)
        path = record(name)
        if git("show", ":toolbar.ini") != other or (repo / "display.ini").read_bytes() != new:
            raise RuntimeError(f"Unrelated change after {name}")
        checks[name] = hashlib.sha256(expected).hexdigest()
        return path

    record("split")
    toggle("partial", first, 962, 223)
    toggle("all", new, 962, 135)
    toggle("none", old, 962, 135)
    starting = text_area(toggle("second", second, 962, 685))
    wheel()
    scrolled = text_area(record("scrolled"))
    if starting == scrolled:
        raise RuntimeError("Text did not scroll")
    off = text_area(toggle("key-off", old))
    on = text_area(toggle("key-on", second))
    if not scrolled == off == on:
        raise RuntimeError("Changed viewport after inclusion")
    key(hwnd, 0x24)
    drag(hwnd, (903, 370), (773, 370))
    toggle("both", both, 832, 223)
    click(hwnd, 1323, 104)
    record("unified")
    toggle("unified-second", second, 493, 223)
    toggle("restored", old, 493, 706)
    click(hwnd, 1275, 104)
    record("second-focused")
    key(hwnd, 0x24)
    option(195)
    record("numbers-off")
    toggle("without-numbers", first, 797, 223)
    toggle("cleared", old, 797, 223)
    toggle("partial-file", first, 797, 223)
    toggle("tree-all", new, 103, 156)
    toggle("tree-clear", old, 103, 156)
    return dict(index_sha256=checks, other_index_unchanged=True, working_file_unchanged=True,
                shortcut="F3", scrolled_text_sha256=[scrolled, off, on])


if __name__ == "__main__":
    main(inclusion, bindings=[("diff.toggle", "F3")])
