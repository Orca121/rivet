"""Drive a paged combined log with four disposable repositories on Windows."""
import ctypes
from ctypes import wintypes
import subprocess
import time

from PIL import Image
from probe_workspace import click, key


class Repositories:
    def __init__(self, root, env, config):
        self.env = env
        self.paths = []
        for i, name in enumerate(("atlas", "beacon", "canvas")):
            path = root / name
            path.mkdir()
            self.git(path, "init", "-b", "main")
            self.git(path, "config", "core.hooksPath", str(root / "no-hooks"))
            stream = []
            for n in range(34):
                when = 1700050000 + (n * 3 + i) * 60
                message = f"Update {name} sample {n + 1}"
                stream.append(f"commit refs/heads/main\ncommitter Fixture <test@example.invalid> {when} +0000\n"
                              f"data {len(message)}\n{message}\n\n")
            self.git(path, "fast-import", "--quiet", data="".join(stream).encode())
            self.paths.append(path)
        with config.open("a", encoding="utf-8") as file:
            for path in self.paths:
                file.write(f"recent={path}\n")
        self.before = self.state()

    def git(self, path, *args, data=None):
        return subprocess.check_output(["git", *args], cwd=path, env=self.env, input=data).decode().strip()

    def state(self):
        return [(self.git(p, "rev-parse", "HEAD"), self.git(p, "status", "--porcelain")) for p in self.paths]

    def exercise(self, out, hwnd, scale, frame, report):
        def crop(name, rect):
            with Image.open(out / (name + ".png")) as im:
                return im.crop(tuple(round(v * scale) for v in rect)).convert("RGB")

        def wait(name, condition):
            for _ in range(32):
                time.sleep(0.7)
                frame(name)
                if condition():
                    return
            raise RuntimeError("Unexpected view in " + name)

        def has_rows(name):
            region = crop(name, (500, 119, 1315, 347))
            return sum(n for n, (r, g, b) in region.getcolors(1000000) if min(r, g, b) > 120) > 400 * scale**2

        def blue(name, rect):
            colors = crop(name, rect).getcolors(1000000)
            return sum(n for n, (r, g, b) in colors if b > 180 and r < 105 and g < 160)

        def count(name):
            return crop(name, (353, 51, 406, 73)).tobytes()

        click(hwnd, 57, 123)
        for _ in range(3):
            key(hwnd, 0x28)
            key(hwnd, 0x20)
        frame("selected")
        if blue("selected", (45, 111, 70, 216)) < 610 * scale**2:
            raise RuntimeError("Four repositories were not selected")
        key(hwnd, 0x0D)
        frame("loading")
        button = (1300, 44, 1396, 82)
        if blue("loading", button) > 80 * scale**2 or has_rows("loading"):
            raise RuntimeError("Load completed before cancellation")
        click(hwnd, 1354, 63)
        time.sleep(3)
        frame("cancelled")
        if blue("cancelled", button) < 500 * scale**2 or has_rows("cancelled") or count("cancelled") != count("selected"):
            raise RuntimeError("Cancel left stale results or did not restore the load button")
        report.update(cancelled_before_results=True)
        key(hwnd, 0x0D)
        wait("combined", lambda: has_rows("combined"))
        click(hwnd, 1268, 63)
        wait("more", lambda: count("combined") != count("more") and has_rows("more"))
        user = ctypes.windll.user32
        point = wintypes.POINT(round(838 * scale), round(379 * scale))
        user.PostMessageW(hwnd, 0x200, 0, point.x | (point.y << 16))
        if not user.ClientToScreen(hwnd, ctypes.byref(point)):
            raise RuntimeError("Cannot locate the history list")
        for _ in range(36):
            user.PostMessageW(hwnd, 0x20A, (-120 & 0xffff) << 16, (point.x & 0xffff) | (point.y << 16))
            time.sleep(0.04)
        time.sleep(0.6)
        frame("scrolled")
        first = (439, 117, 1275, 222)
        if crop("scrolled", first).tobytes() == crop("more", first).tobytes():
            raise RuntimeError("The combined history did not scroll")
        click(hwnd, 1354, 63)
        wait("refreshed", lambda: count("combined") == count("refreshed") and has_rows("refreshed"))
        if crop("refreshed", first).tobytes() != crop("combined", first).tobytes():
            raise RuntimeError("Refresh did not return to the newest entries")
        click(hwnd, 57, 123)
        frame("deselected")
        if has_rows("deselected"):
            raise RuntimeError("Repository selection retained stale rows")
        report.update(paged=True, scrolled=True, refresh_restored_first_rows=True, deselection_cleared=True)
        if self.state() != self.before:
            raise RuntimeError("Reading history changed a repository")
        report.update(roots=len(self.paths) + 1, extra_heads=[head for head, _ in self.before])
