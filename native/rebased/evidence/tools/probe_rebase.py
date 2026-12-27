"""Exercise a long rebase through Git Log in the private Project fixture."""
import ctypes
import subprocess
import time

from PIL import Image
from probe_workspace import click, key


class RebaseFixture:
    def __init__(self, repo, env, base, conflict):
        self.repo = repo
        self.env = env
        self.base = base
        self.conflict = conflict
        if conflict:
            (repo / "src/main.rs").write_bytes(b'fn main() { println!("earlier"); }\n')
        self.git("commit", "-m", "Add sample lines", "--", "src/main.rs")
        self.start = self.git("rev-parse", "HEAD")
        if conflict:
            self.replayed = b'fn main() { println!("replayed"); }\n'
            (repo / "src/main.rs").write_bytes(self.replayed)
            self.git("commit", "-m", "Replay local change", "--", "src/main.rs")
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
            for _ in range(24):
                time.sleep(0.5)
                frame(name)
                region = pixels(name, (780, 661, 1119, 723))
                n = sum(count for count, c in region.getcolors(1000000) if c in ((56, 113, 225), (75, 128, 230)))
                if (n > 800 * scale**2) == visible:
                    return
            raise RuntimeError(f"Unexpected dialog state in {name}")

        def open_plan(name):
            y = 157 if self.conflict else 703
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
        from probe_recovery import Recovery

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
            Recovery.primary(hwnd, out, name, scale, second=secondary)

        def done():
            return not (self.repo / ".git/rebase-merge").exists() and self.git("branch", "--show-current") == "main"

        path = self.repo / "src/main.rs"
        name = f"conflict-{iteration}"
        wait(name, lambda: self.git("diff", "--name-only", "--diff-filter=U") == "src/main.rs")
        if self.git("rev-parse", "REBASE_HEAD") != self.tip or self.git("rev-parse", "HEAD") != self.base:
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
        primary(name)
        time.sleep(0.8)
        frame("conflict-editor")
        click(hwnd, 75, 812)
        frame("accept-replayed")
        if state() != paused:
            raise RuntimeError("The preview changed Git state")
        click(hwnd, 1352, 812)
        wait("staged", lambda: not self.git("ls-files", "-u"))
        if self.git("rev-parse", "HEAD") != self.base or self.git("diff", "--cached", "--name-only") != "src/main.rs":
            raise RuntimeError("Staging the resolution changed the tip or staged other files")
        if path.read_bytes() != self.replayed:
            raise RuntimeError("Rivet selected the wrong conflict side")
        primary("staged")
        wait("resumed", done)
        report.update(original_head=self.tip, dropped_commit=self.start, preview_read_only=True, resolution_staged=True)

    def verify(self, report):
        if self.conflict:
            if self.git("rev-parse", "HEAD^") != self.base or self.git("diff", self.tip, "HEAD"):
                raise RuntimeError("Continue did not preserve the resolved tree and expected parent")
            if self.git("log", "-1", "--format=%s") != "Replay local change" or self.git("diff", "--cached") or self.git("diff"):
                raise RuntimeError("Unexpected commit message, index or worktree after Continue")
            if (self.repo / "binary.dat").read_bytes() != b"\0abcd" or (self.repo / "src/local.txt").read_bytes() != b"untracked\n":
                raise RuntimeError("Conflict recovery modified untracked files")
            report.update(new_head=self.git("rev-parse", "HEAD"), resumed=True, index_clean=True, untracked_unchanged=True)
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
