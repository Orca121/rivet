"""Drive a paged combined log with four disposable repositories on Windows."""
import ctypes
from ctypes import wintypes
import subprocess
import time

from PIL import Image
from probe_workspace import click, key


class Repositories:
    def __init__(self, root, env, config, jump=False):
        self.env = env
        self.jump = jump
        self.paths = []
        for i, name in enumerate(("atlas", "beacon", "canvas")):
            path = root / name
            path.mkdir()
            self.git(path, "init", "-b", "main")
            self.git(path, "config", "core.hooksPath", str(root / "no-hooks"))
            stream = []
            for n in range(704 if jump else 34):
                when = 1700050000 + (n * 3 + i) * 60
                message = f"Update {name} sample {n + 1}"
                content = f"{name} revision {n + 1}\n"
                stream.append(f"commit refs/heads/main\ncommitter Fixture <test@example.invalid> {when} +0000\n"
                              f"data {len(message)}\n{message}\nM 100644 inline {name}.txt\n"
                              f"data {len(content)}\n{content}\n\n")
            self.git(path, "fast-import", "--quiet", data="".join(stream).encode())
            self.git(path, "restore", "--source", "HEAD", "--staged", "--worktree", "--", f"{name}.txt")
            self.paths.append(path)
        if jump:
            self.old = self.git(self.paths[1], "rev-parse", "HEAD~703")
            self.git(self.paths[0], "tag", "first-atlas", "HEAD~703")
        with config.open("a", encoding="utf-8") as file:
            for path in self.paths:
                file.write(f"recent={path}\n")
        self.before = self.state()

    def git(self, path, *args, data=None):
        return subprocess.check_output(["git", *args], cwd=path, env=self.env, input=data).decode().strip()

    def state(self):
        return [(self.git(p, "rev-parse", "HEAD"), self.git(p, "status", "--porcelain")) for p in self.paths]

    def exercise(self, out, hwnd, scale, frame, report, reference_repo=None):
        purple = (138, 98, 169)
        green = (69, 126, 82)
        brown = (150, 112, 68)
        blue = (65, 124, 165)
        user = ctypes.windll.user32

        def pixels(name, rect):
            with Image.open(out / (name + ".png")) as im:
                return im.crop(tuple(round(v * scale) for v in rect)).convert("RGB")

        def wait(name, condition):
            for _ in range(45 if self.jump else 22):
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
            return pixels(name, area).tobytes() == pixels("detail", area).tobytes()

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
        if reference_repo:
            self.references(reference_repo, hwnd, scale, frame, wait, pixels, idle, opened, marker, report)
            return
        if self.jump:
            def jump(text):
                click(hwnd, 979, 99)
                for char in text:
                    user.PostMessageW(hwnd, 0x102, ord(char), 1)
                time.sleep(0.35)
                key(hwnd, 0x0D)

            def row_color(name, y):
                return pixels(name, (580, y, 581, y + 1)).getpixel((0, 0))

            selected = row_color("detail", 130)

            def at(name, y, color):
                return row_color(name, y) == selected and marker(name, color) and has_file(name)

            jump(self.old[:12].upper())
            wait("deep", lambda name: last_page(name) and at(name, 756, green))
            jump("first-atlas")
            wait("tag", lambda name: last_page(name) and at(name, 782, brown))
            key(hwnd, 0x25)
            wait("child", lambda name: at(name, 704, brown))
            key(hwnd, 0x27)
            wait("parent", lambda name: at(name, 782, brown))
            refresh()
            wait("deep-refresh", lambda name: idle(name) and last_page(name) and at(name, 782, brown))
            jump("main")
            wait("tip", lambda name: stripes(name) == [brown, purple, green] and at(name, 130, brown))
            key(hwnd, 0x24)
            wait("home", lambda name: opened(name) and at(name, 130, purple))
            key(hwnd, 0x23)
            wait("end", lambda name: last_page(name) and row_color(name, 808) == selected and marker(name, blue))
            key(hwnd, 0x24)
            wait("back-home", lambda name: opened(name) and at(name, 130, purple))
            if self.state() != self.before or self.git(self.paths[0], "rev-parse", "first-atlas") != self.git(self.paths[0], "rev-parse", "HEAD~703"):
                raise RuntimeError("Navigation changed a repository")
            report.update(roots=4, commits=2113, extra_heads=[head for head, _ in self.before],
                          prefix=self.old[:12].upper(), hash_row=2111, tag_row=2112, child_row=2109,
                          parent_row=2112, refresh_row=2112, main_in_selected_root=3, home_end_home=True)
            return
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

    def references(self, repo, hwnd, scale, frame, wait, pixels, idle, opened, marker, report):
        user = ctypes.windll.user32
        beacon = self.paths[1]
        green = (69, 126, 82)

        def refs(path):
            raw = self.git(path, "for-each-ref", "--format=%(refname) %(objectname)")
            return dict(line.split(" ", 1) for line in raw.splitlines())

        def open_dialog(name, text, tag=False, y=234):
            point = round(552 * scale) | (round(y * scale) << 16)
            for message, pressed in ((0x200, 0), (0x204, 2), (0x205, 0)):
                user.PostMessageW(hwnd, message, pressed, point)
            time.sleep(0.95)
            frame(name + "-menu")
            click(hwnd, 635, y + (236 if tag else 210))
            time.sleep(1)
            for char in text:
                user.PostMessageW(hwnd, 0x102, ord(char), 1)
            time.sleep(0.55)
            frame(name)
            if green not in pixels(name, (490, 345, 610, 450)).getdata():
                raise RuntimeError("Wrong target in " + name)

        def settled(name):
            return opened(name) and idle(name) and marker(name, green)

        def submit(name, reference, oid):
            key(hwnd, 0x0D)
            wait(name, lambda shot: settled(shot) and refs(beacon).get(reference) == oid)
            time.sleep(1)
            frame(name)

        def link(name):
            image = pixels(name, (1090, 757, 1395, 811))
            points = [(i % image.width, i // image.width) for i, color in enumerate(image.getdata())
                      if color == (56, 113, 225)]
            if len(points) < 6:
                return None
            xs, ys = zip(*points)
            return 1090 + (min(xs) + max(xs)) / (2 * scale), 757 + (min(ys) + max(ys)) / (2 * scale)

        other = [repo, self.paths[0], self.paths[2]]
        untouched = [refs(path) for path in other]
        initial = refs(beacon)
        target = self.git(beacon, "rev-parse", "HEAD~1")
        earlier = self.git(beacon, "rev-parse", "HEAD~2")
        open_dialog("cancel", "dont-create", tag=True)
        key(hwnd, 0x1B)
        wait("cancelled", settled)
        if refs(beacon) != initial:
            raise RuntimeError("Cancelled tag modified references")
        open_dialog("branch", "feature/review")
        click(hwnd, 505, 455)
        frame("unchecked")
        submit("branch-created", "refs/heads/feature/review", target)
        if self.state() != self.before:
            raise RuntimeError("Unchecked branch creation switched the worktree")
        open_dialog("tag", "v1-review", tag=True)
        submit("tag-created", "refs/tags/v1-review", target)
        open_dialog("duplicate", "v1-review", tag=True, y=312)
        key(hwnd, 0x0D)
        frame("rejected")
        if green not in pixels("rejected", (490, 345, 610, 450)).getdata():
            raise RuntimeError("Duplicate tag was accepted")
        key(hwnd, 0x1B)
        wait("dismissed", settled)
        checkout = "topic/checkout-from-history"
        open_dialog("checkout", checkout, y=312)
        submit("switched", "refs/heads/" + checkout, earlier)
        wait("containing", link)
        show = link("containing")
        click(hwnd, *show)
        wait("expanded", lambda shot: link(shot) and link(shot)[0] < show[0] - 30)
        click(hwnd, *link("expanded"))
        wait("collapsed", lambda shot: link(shot) and abs(link(shot)[0] - show[0]) < 3)
        user.PostMessageW(hwnd, 0x200, 0, round(668 * scale) | (round(99 * scale) << 16))
        wait("restored", lambda shot: pixels(shot, (1015, 758, 1395, 791)).tobytes()
             == pixels("containing", (1015, 758, 1395, 791)).tobytes())
        expected = {**initial, "refs/heads/feature/review": target, "refs/tags/v1-review": target,
                    "refs/heads/" + checkout: earlier}
        if refs(beacon) != expected or [refs(path) for path in other] != untouched:
            raise RuntimeError("Unexpected ref updates")
        after = self.before.copy()
        after[1] = (earlier, "")
        if self.state() != after or self.git(beacon, "branch", "--show-current") != checkout:
            raise RuntimeError("Incorrect checkout state")
        if (beacon / "beacon.txt").read_text().strip() != "beacon revision 32":
            raise RuntimeError("The worktree does not match the selected commit")
        report.update(roots=4, target_root="beacon", before_refs=initial, after_refs=refs(beacon),
                      cancelled=True, duplicate_rejected=True, checkout_optional=True,
                      other_roots_unchanged=True, checkout_file="beacon revision 32", expanded_and_collapsed=True)
