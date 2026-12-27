"""Exercise a long rebase through Git Log in the private Project fixture."""
import ctypes
import subprocess
import time

from PIL import Image
from probe_workspace import click, key


class RebaseFixture:
    def __init__(self, repo, env, base, mode):
        self.repo = repo
        self.env = env
        self.base = base
        self.successive = mode == "--rebase-successive"
        self.conflict = mode == "--rebase-conflict" or self.successive
        self.reword = mode == "--reword"
        paths = ["src/main.rs"]
        if self.successive:
            (repo / "docs/notes.md").write_bytes(b"# Earlier notes\n")
            paths.append("docs/notes.md")
        if self.conflict:
            (repo / "src/main.rs").write_bytes(b'fn main() { println!("earlier"); }\n')
        self.git("commit", "-m", "Add sample lines\n\nOriginal body" if self.reword else "Add sample lines", "--", *paths)
        self.start = self.git("rev-parse", "HEAD")
        if self.reword:
            self.message = "修正项目说明\n\n#42 Keep this line"
            (repo / "docs/notes.md").write_bytes(b"# Example\n")
            self.git("commit", "-m", "Keep this subject", "--", "docs/notes.md")
        elif self.conflict:
            self.replayed = b'fn main() { println!("replayed"); }\n'
            (repo / "src/main.rs").write_bytes(self.replayed)
            self.git("commit", "-m", "Replay local change", "--", "src/main.rs")
            self.first_replay = self.git("rev-parse", "HEAD")
            if self.successive:
                self.notes = b"# Replayed notes\n"
                (repo / "docs/notes.md").write_bytes(self.notes)
                self.git("commit", "-m", "Replay notes", "--", "docs/notes.md")
        else:
            for n in range(1, 23):
                (repo / "docs/notes.md").write_bytes(f"# Example {n}\n".encode())
                self.git("commit", "-m", f"Edit notes {n}", "--", "docs/notes.md")
        self.tip = self.git("rev-parse", "HEAD")

    def git(self, *args):
        return subprocess.check_output(["git", *args], cwd=self.repo, env=self.env).decode().strip()

    def exercise(self, out, hwnd, scale, frame, state, report, iteration):
        user = ctypes.windll.user32
        before = state()

        def pixels(name, rect):
            with Image.open(out / (name + ".png")) as image:
                return image.crop(tuple(round(x * scale) for x in rect)).convert("RGB")

        def button(name, visible=True):
            header = (54, 2, 65, 6)
            initial = pixels(f"ready-{iteration}", header).tobytes()
            for _ in range(24):
                time.sleep(0.5)
                frame(name)
                if not visible and pixels(name, header).tobytes() != initial:
                    continue
                region = pixels(name, (780, 661, 1119, 723))
                n = sum(count for count, c in region.getcolors(1000000) if c in ((56, 113, 225), (75, 128, 230)))
                if (n > 800 * scale**2) == visible:
                    return
            raise RuntimeError(f"Unexpected dialog state in {name}")

        def open_plan(name):
            y = 183 if self.successive else 157 if self.conflict or self.reword else 703
            point = round(552 * scale) | (round(y * scale) << 16)
            for message, pressed in ((0x200, 0), (0x204, 2), (0x205, 0)):
                user.PostMessageW(hwnd, message, pressed, point)
            for _ in range(12):
                time.sleep(0.65)
                frame(name + "-menu")
                with Image.open(out / (name + "-menu.png")) as shot:
                    ys = [row for row in range(max(100, y - 220), min(850, y + 215))
                          if shot.getpixel((round(560*scale), round(row*scale)))[:3] == (38, 40, 44)]
                if len(ys) > 140:
                    click(hwnd, 636, ys[-1] - 14)
                    button(name)
                    return
            raise RuntimeError("Missing Git Log menu")

        def selected_row(name):
            with Image.open(out / (name + ".png")) as shot:
                ys = [y for y in range(230, 606) if shot.getpixel((round(1091 * scale), round(y * scale)))[:3] == (42, 67, 113)]
                if not ys:
                    raise RuntimeError("Selection does not reach the author column in " + name)
                return ys[0]

        if self.reword:
            def edit(name, expect_warning=None):
                for _ in range(12):
                    time.sleep(0.45)
                    frame(name)
                    with Image.open(out / (name + ".png")) as shot:
                        points = [y for y in range(555, 657)
                                  if shot.getpixel((round(998 * scale), round(y * scale)))[:3] in ((56, 113, 225), (75, 128, 230))]
                    if len(points) >= 14:
                        if expect_warning is not None and warning(name) != expect_warning:
                            continue
                        return round((points[0] + points[-1]) / 2)
                if expect_warning is not None:
                    raise RuntimeError(f"Unexpected validation state in {name}")
                raise RuntimeError("Message editor not found in " + name)

            def warning(name):
                colors = pixels(name, (320, 490, 850, 635)).getcolors(1000000)
                return sum(n for n, (r, g, b) in colors if r > 165 and g < 135 and b < 135) >= 30 * scale**2

            def type_lines(message):
                for i, line in enumerate(message.split("\n")):
                    if i:
                        key(hwnd, 0x0D)
                    for char in line:
                        user.PostMessageW(hwnd, 0x102, ord(char), 1)
                    time.sleep(0.45)

            open_plan("plan")
            key(hwnd, ord("R"))
            edit("original")
            type_lines("Discard this draft")
            key(hwnd, 0x1B)
            button("cancelled")
            click(hwnd, 430, 214)
            y = edit("restored")
            body = (342, 292, 420, 356)
            if pixels("original", body).tobytes() != pixels("restored", body).tobytes() or before != state():
                raise RuntimeError("Escape did not restore the original message and Git state")
            key(hwnd, 0x08)
            time.sleep(0.5)
            click(hwnd, 998, y)
            edit("blank", True)
            click(hwnd, 533, 411)
            type_lines(self.message)
            y = edit("edited", False)
            click(hwnd, 998, y)
            button("preview")
            key(hwnd, 0x0D)
            button("confirm")
            if before != state():
                raise RuntimeError("Editing the plan changed the repository")
            click(hwnd, 910, 692)
            for _ in range(40):
                time.sleep(0.4)
                if self.git("rev-parse", "HEAD") != self.tip and not (self.repo / ".git/rebase-merge").exists():
                    break
            button("finished", False)
            report.update(original_head=self.tip, selected=self.start, blank_rejected=True, preview_read_only=True,
                          cancel_restored_message=True, warning_cleared=True)
            return
        if self.conflict:
            open_plan(f"plan-{iteration}")
            key(hwnd, ord("D"))
            key(hwnd, 0x0D)
            button(f"review-{iteration}")
            click(hwnd, 910, 692)
            self.recover(hwnd, out, scale, frame, state, before, report, iteration)
            return
        open_plan("plan")
        key(hwnd, 0x23)
        frame("end")
        if selected_row("end") - selected_row("plan") < 250:
            raise RuntimeError("End did not scroll to the last commit")
        key(hwnd, 0x24)
        key(hwnd, ord("D"))
        key(hwnd, ord("A"))
        button("review")
        click(hwnd, 989, 692)
        button("back")
        click(hwnd, 1025, 214)
        button("earlier")
        if pixels("plan", (332, 166, 767, 191)).tobytes() == pixels("earlier", (332, 166, 767, 191)).tobytes():
            raise RuntimeError("Load Earlier Commits did not extend the range")
        key(hwnd, 0x1B)
        button("cancelled", False)
        if before != state():
            raise RuntimeError("Cancelling the preview changed the repository")
        open_plan("stale")
        key(hwnd, ord("D"))
        key(hwnd, 0x0D)
        button("stale-review")
        path = self.repo / "README.md"
        original = path.read_bytes()
        late = original + b"late edit\n"
        path.write_bytes(late)
        click(hwnd, 910, 692)
        for _ in range(20):
            time.sleep(0.55)
            frame("blocked")
            colors = pixels("blocked", (310, 360, 1130, 490)).getcolors(1000000)
            if sum(n for n, (r, g, b) in colors if r > 165 and g < 135 and b < 135) > 35 * scale**2:
                break
        else:
            raise RuntimeError("No late edit warning")
        if state()[:2] != before[:2] or path.read_bytes() != late:
            raise RuntimeError("Rebase changed the repository after a late edit")
        key(hwnd, 0x1B)
        path.write_bytes(original)
        open_plan("retry")
        key(hwnd, ord("D"))
        key(hwnd, 0x0D)
        button("confirm")
        if before != state():
            raise RuntimeError("The editor changed history before confirmation")
        click(hwnd, 910, 692)
        for _ in range(60):
            time.sleep(0.5)
            if self.git("rev-parse", "HEAD") != self.tip and not (self.repo / ".git/rebase-merge").exists():
                break
        button("finished", False)
        report.update(cancel_preserved_state=True, reviewed_before_write=True, range_size=23,
                      scrolled_to_end=True, loaded_earlier=True, late_edit_blocked=True,
                      selected=self.start, original_head=self.tip)

    def recover(self, hwnd, out, scale, frame, state, before, report, iteration):
        from probe_recovery import BLUES, Recovery

        def wait(name, condition):
            for _ in range(50):
                time.sleep(0.4)
                if condition():
                    time.sleep(1.3)
                    frame(name)
                    return
            frame(name + "-error")
            raise RuntimeError("Missing Git state for " + name)

        def primary(name, secondary=False):
            for _ in range(18):
                with Image.open(out / (name + ".png")) as shot:
                    region = shot.crop(tuple(round(v * scale) for v in (45, 738, 360, 822))).convert("RGB")
                    if sum(n for n, c in region.getcolors(1000000) if c in BLUES) >= 650 * scale**2:
                        Recovery.primary(hwnd, out, name, scale, second=secondary)
                        return
                time.sleep(0.45)
                frame(name)
            raise RuntimeError("Missing recovery controls in " + name)

        def done():
            return not (self.repo / ".git/rebase-merge").exists() and self.git("branch", "--show-current") == "main"

        path = self.repo / "src/main.rs"
        name = f"conflict-{iteration}"
        wait(name, lambda: self.git("diff", "--name-only", "--diff-filter=U") == "src/main.rs")
        if self.git("rev-parse", "REBASE_HEAD") != self.first_replay or self.git("rev-parse", "HEAD") != self.base:
            raise RuntimeError("Git stopped on the wrong commit")
        paused = state()
        if not iteration:
            primary(name, True)
            time.sleep(1.4)
            frame("abort-review")
            primary("abort-review")
            frame("abort-cancelled")
            if state() != paused or not (self.repo / ".git/rebase-merge").exists():
                raise RuntimeError("Cancel modified the paused rebase")
            primary("abort-cancelled", True)
            time.sleep(1.4)
            frame("abort-confirm")
            click(hwnd, 84, 802)
            wait("aborted", done)
            if state() != before or path.read_bytes() != self.replayed:
                raise RuntimeError("Abort did not restore the original state")
            report.update(abort_cancelled=True, abort_restored_state=True)
            return

        def resolve(capture, prefix, filename, expected):
            stopped = state()
            parent = self.git("rev-parse", "HEAD")
            primary(capture)
            time.sleep(0.8)
            frame(prefix + "conflict-editor")
            click(hwnd, 75, 812)
            frame(prefix + "accept-replayed")
            if state() != stopped:
                raise RuntimeError("The preview changed Git state")
            click(hwnd, 1352, 812)
            wait(prefix + "staged", lambda: not self.git("ls-files", "-u"))
            if self.git("rev-parse", "HEAD") != parent or self.git("diff", "--cached", "--name-only") != filename:
                raise RuntimeError("Staging the resolution changed the tip or staged other files")
            if (self.repo / filename).read_bytes() != expected:
                raise RuntimeError("Rivet selected the wrong conflict side")
            primary(prefix + "staged")

        resolve(name, "", "src/main.rs", self.replayed)
        if self.successive:
            wait("second-conflict", lambda: self.git("diff", "--name-only", "--diff-filter=U") == "docs/notes.md")
            if self.git("rev-parse", "REBASE_HEAD") != self.tip or self.git("rev-parse", "HEAD^") != self.base:
                raise RuntimeError("Unexpected second rebase stop")
            if self.git("log", "-1", "--format=%s") != "Replay local change" or path.read_bytes() != self.replayed:
                raise RuntimeError("The first resolution was lost")
            report.update(first_replay=self.first_replay, first_resolution=self.git("rev-parse", "HEAD"))
            resolve("second-conflict", "second-", "docs/notes.md", self.notes)
        wait("resumed", done)
        report.update(original_head=self.tip, dropped_commit=self.start, preview_read_only=True, resolution_staged=True)

    def verify(self, report):
        if self.reword:
            if self.git("log", "-1", "--format=%B", "HEAD^") != self.message:
                raise RuntimeError("Unexpected edited message: " + repr(self.git("log", "-1", "--format=%B", "HEAD^")))
            if self.git("log", "-1", "--format=%B") != "Keep this subject" or self.git("rev-parse", "HEAD~2") != self.base:
                raise RuntimeError("Reword changed another message or parent")
            if self.git("diff", self.tip, "HEAD") or self.git("diff", "--cached") or self.git("diff"):
                raise RuntimeError("Reword changed the tree or index")
            report.update(new_head=self.git("rev-parse", "HEAD"), edited_message=self.message,
                          unchanged_next_message=True, tree_and_index_unchanged=True)
            return
        if self.conflict:
            parent = report["first_resolution"] if self.successive else self.base
            subject = "Replay notes" if self.successive else "Replay local change"
            if self.git("rev-parse", "HEAD^") != parent or self.git("diff", self.tip, "HEAD"):
                raise RuntimeError("Continue did not preserve the resolved tree and expected parent")
            if self.git("log", "-1", "--format=%s") != subject or self.git("diff", "--cached") or self.git("diff"):
                raise RuntimeError("Unexpected commit message, index or worktree after Continue")
            if (self.repo / "binary.dat").read_bytes() != b"\0abcd" or (self.repo / "src/local.txt").read_bytes() != b"untracked\n":
                raise RuntimeError("Conflict recovery modified untracked files")
            report.update(new_head=self.git("rev-parse", "HEAD"), resumed=True, index_clean=True, untracked_unchanged=True)
            if self.successive:
                report.update(resolved_in_order=["src/main.rs", "docs/notes.md"])
            return
        if self.git("rev-parse", "ORIG_HEAD") != self.tip or self.git("rev-parse", "HEAD~22") != self.base:
            raise RuntimeError("Unexpected old tip or new parent")
        subjects = self.git("log", "--reverse", "--format=%s", f"{self.base}..HEAD").splitlines()
        if subjects != [f"Edit notes {i}" for i in range(1, 23)]:
            raise RuntimeError("The rebase changed the wrong commits")
        if self.git("diff", "--name-only", self.tip, "HEAD") != "src/main.rs" or self.git("diff", "HEAD"):
            raise RuntimeError("Unexpected content change")
        if self.git("diff", self.base, "HEAD", "--", "src/main.rs") or self.git("diff", "--cached"):
            raise RuntimeError("The dropped file or index differs from the base")
        if (self.repo / "binary.dat").read_bytes() != b"\0abcd" or (self.repo / "src/local.txt").read_bytes() != b"untracked\n":
            raise RuntimeError("Rebase modified an untracked file")
        report.update(new_head=self.git("rev-parse", "HEAD"), dropped=1, retained=len(subjects),
                      orig_head_verified=True, index_clean=True, untracked_unchanged=True)
