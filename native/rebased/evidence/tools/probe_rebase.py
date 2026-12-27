"""Exercise a long rebase through Git Log in the private Project fixture."""
import ctypes
import subprocess
import time

from PIL import Image
from probe_workspace import click, key


class RebaseFixture:
    def __init__(self, repo, env, base):
        self.repo = repo
        self.env = env
        self.base = base
        self.git("commit", "-m", "Add sample lines", "--", "src/main.rs")
        self.start = self.git("rev-parse", "HEAD")
        for n in range(1, 23):
            (repo / "docs/notes.md").write_bytes(f"# Example {n}\n".encode())
            self.git("commit", "-m", f"Edit notes {n}", "--", "docs/notes.md")
        self.tip = self.git("rev-parse", "HEAD")

    def git(self, *args):
        return subprocess.check_output(["git", *args], cwd=self.repo, env=self.env).decode().strip()

    def exercise(self, out, hwnd, scale, frame, state, report):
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
            point = round(552 * scale) | (round(703 * scale) << 16)
            for message, pressed in ((0x200, 0), (0x204, 2), (0x205, 0)):
                user.PostMessageW(hwnd, message, pressed, point)
            for _ in range(12):
                time.sleep(0.65)
                frame(name + "-menu")
                with Image.open(out / (name + "-menu.png")) as shot:
                    ys = [y for y in range(456, 850) if shot.getpixel((round(560*scale), round(y*scale)))[:3] == (38, 40, 44)]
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

    def verify(self, report):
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
