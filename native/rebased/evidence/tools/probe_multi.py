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
                content = f"{name} revision {n + 1}\n"
                stream.append(f"commit refs/heads/main\ncommitter Fixture <test@example.invalid> {when} +0000\n"
                              f"data {len(message)}\n{message}\nM 100644 inline {name}.txt\n"
                              f"data {len(content)}\n{content}\n\n")
            self.git(path, "fast-import", "--quiet", data="".join(stream).encode())
            self.git(path, "restore", "--source", "HEAD", "--staged", "--worktree", "--", f"{name}.txt")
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
        purple = (138, 98, 169)
        green = (69, 126, 82)
        brown = (150, 112, 68)
        blue = (65, 124, 165)
        user = ctypes.windll.user32

        def pixels(name, rect):
            with Image.open(out / (name + ".png")) as im:
                return im.crop(tuple(round(v * scale) for v in rect)).convert("RGB")

        def wait(name, condition):
            for _ in range(22):
                time.sleep(0.6)
                frame(name)
                if condition(name):
                    return
            raise RuntimeError("Unexpected view in " + name)

        def stripes(name):
            column = pixels(name, (85, 118, 86, 200))
            return [column.getpixel((0, round(d * scale))) for d in (12, 38, 64)]

        def opened(name):
            return stripes(name) == [purple, green, brown]

        def file(name):
            return pixels(name, (1066, 146, 1198, 168))

        def has_file(name):
            return sum(n for n, (r, g, b) in file(name).getcolors(100000) if b > 150 and b > r + 35) > 16 * scale**2

        def marker(name, color):
            return color in pixels(name, (1002, 620, 1050, 801)).getdata()

        def refresh():
            click(hwnd, 915, 99)
            user.PostMessageW(hwnd, 0x200, 0, round(668 * scale) | (round(99 * scale) << 16))

        def idle(name):
            area = (905, 90, 925, 108)
            return pixels(name, area).tobytes() == pixels("other-root", area).tobytes()

        def last_page(name):
            return blue in pixels(name, (84, 772, 88, 822)).getdata()

        def paths(name):
            click(hwnd, 497, 99)
            frame(name)

        def scroll(ticks):
            point = wintypes.POINT(round(668 * scale), round(379 * scale))
            user.PostMessageW(hwnd, 0x200, 0, point.x | (point.y << 16))
            if not user.ClientToScreen(hwnd, ctypes.byref(point)):
                raise RuntimeError("Cannot locate the history list")
            for _ in range(abs(ticks)):
                delta = -120 if ticks < 0 else 120
                user.PostMessageW(hwnd, 0x20A, (delta & 0xffff) << 16, (point.x & 0xffff) | (point.y << 16))
                time.sleep(0.04)
            time.sleep(0.7)

        paths("paths")
        click(hwnd, 554, 151)
        wait("combined", opened)
        click(hwnd, 355, 130)
        wait("detail", has_file)
        click(hwnd, 85, 130)
        wait("names", lambda name: pixels(name, (178, 125, 181, 134)).getpixel((0, 0)) == purple)
        click(hwnd, 355, 156)
        wait("other-root", lambda name: has_file(name) and file(name).tobytes() != file("detail").tobytes())
        if not marker("other-root", green) or not marker("detail", purple):
            raise RuntimeError("Details do not identify the selected repository")
        refresh()
        wait("refreshed", lambda name: idle(name) and opened(name) and has_file(name) and marker(name, green))
        if file("refreshed").tobytes() != file("other-root").tobytes():
            raise RuntimeError("Refresh changed the selected file")
        click(hwnd, 1094, 154, twice=True)
        time.sleep(1)
        frame("diff")
        if opened("diff"):
            raise RuntimeError("File double click did not open Diff")
        key(hwnd, 0x1B)
        wait("returned", lambda name: opened(name) and has_file(name) and marker(name, green))
        click(hwnd, 85, 130)
        scroll(-38)
        frame("scrolled")
        time.sleep(1.6)
        scroll(-18)
        wait("last", last_page)
        click(hwnd, 355, 782)
        wait("late", lambda name: has_file(name) and marker(name, brown))
        refresh()
        wait("late-refresh", lambda name: idle(name) and last_page(name) and marker(name, brown))
        if file("late-refresh").tobytes() != file("late").tobytes():
            raise RuntimeError("Refresh lost the selection past the first page")
        paths("selected-roots")
        click(hwnd, 553, 197)
        wait("filtered", lambda name: stripes(name) == [purple, brown, purple])
        paths("filtered-roots")
        click(hwnd, 554, 271)
        wait("single", lambda name: all(c not in (blue, purple, brown, green) for c in stripes(name)))
        if self.state() != self.before:
            raise RuntimeError("Reading history changed a repository")
        report.update(roots=len(self.paths) + 1, extra_heads=[head for head, _ in self.before],
                      distinct_files=True, names_toggled=True, root_detail_marker=True,
                      refreshed_selection=True, opened_diff=True, returned_to_log=True, loaded_oldest=True,
                      late_selection_preserved=True, filtered=True, restored_single=True)
