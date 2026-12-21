"""Drive two actual rebase conflicts through Update Project on Windows."""
import subprocess
import time

from PIL import Image

from probe_git_settings import GitOptions
from probe_project import setup
from probe_workspace import click, key


BLUES = ((56, 113, 225), (75, 128, 230))


class Recovery(GitOptions):
    file = "src/main.rs"
    local_text = b'fn main() { println!("local"); }\n'
    incoming_text = b'fn main() { println!("incoming"); }\n'

    def prepare(self, config, root, state):
        self.state = state
        with config.open("a") as stream:
            stream.write("update_method=rebase\nshortcut=menu.update=F7\n")

        def change(folder, data, title):
            (folder / self.file).write_bytes(data)
            self.git(folder, "add", self.file)
            self.git(folder, "commit", "-q", "-m", title)
            return self.git(folder, "rev-parse", "HEAD")

        source = root / "team"
        self.tip = change(source, self.incoming_text, "Edit the team file")
        self.local = change(self.repo, self.local_text, "Edit locally")
        self.initial = self.state()
        oracle = root / "oracle"
        oracle.mkdir()
        other, self.oracle_state, _ = setup(oracle, self.env)
        self.git(other, "remote", "add", "team", source.as_posix())
        if change(other, self.local_text, "Edit locally") != self.local:
            raise RuntimeError("The starting HEADs do not match")
        conflict = subprocess.run(
            [self.binary, "pull", "--quiet", "--rebase", "team", "updates"],
            cwd=other, env=self.env, capture_output=True,
        )
        if not conflict.returncode or self.git(other, "rev-parse", "REBASE_HEAD") != self.local:
            raise RuntimeError("The reference pull did not stop on the local commit")
        self.expected_conflict = self.oracle_state()
        self.git(other, "checkout", "--theirs", "--", self.file)
        self.git(other, "add", self.file)
        self.git(other, "-c", "core.editor=true", "rebase", "--continue")
        self.expected = self.git(other, "rev-parse", "HEAD")
        if self.git(other, "rev-parse", "HEAD^") != self.tip or (other / self.file).read_bytes() != self.local_text:
            raise RuntimeError("The reference resolution selected the wrong side")

    @staticmethod
    def primary(hwnd, out, name, scale, second=False):
        with Image.open(out / (name + ".png")) as shot:
            rect = tuple(round(v * scale) for v in (45, 738, 360, 822))
            image = shot.crop(rect).convert("RGB")
            pixels = image.load()
            points = [(x, y) for y in range(image.height) for x in range(image.width)
                      if pixels[x, y] in BLUES]
            if len(points) < 650 * scale**2:
                raise RuntimeError(f"Missing primary action in {name}")
            x, y = (round(sum(axis) / len(points) / scale) for axis in zip(*points))
            if second:
                x = round(max(p[0] for p in points) / scale) + 42
            click(hwnd, 45 + x, 738 + y)

    def wait_for(self, condition):
        for _ in range(90):
            if condition():
                time.sleep(0.9)
                return
            time.sleep(0.2)
        raise RuntimeError("Timed out waiting for the repository to settle")

    def exercise_recovery(self, out, hwnd, scale, frame, pick, iteration, report):
        def ready(name):
            for _ in range(16):
                frame(name)
                with Image.open(out / (name + ".png")) as shot:
                    rect = tuple(round(v * scale) for v in (45, 738, 360, 822))
                    counts = {color: n for n, color in shot.crop(rect).convert("RGB").getcolors(1000000)}
                    if sum(counts.get(color, 0) for color in BLUES) > 650 * scale**2:
                        return
                time.sleep(0.35)
            raise RuntimeError(f"The Commit dock is still busy at {name}")

        def update(prefix):
            key(hwnd, 0x76)
            time.sleep(0.8)
            frame(prefix + "-review")
            self.confirm(hwnd, out, prefix + "-review", scale)
            self.wait_for(lambda: self.git(self.repo, "diff", "--name-only", "--diff-filter=U") == self.file)
            ready(prefix)
            if self.state() != self.expected_conflict:
                raise RuntimeError("The app did not stop at the expected conflict")

        def ask(name, confirmation):
            self.primary(hwnd, out, name, scale, second=True)
            time.sleep(1.4)
            ready(confirmation)

        pick(754, 669)
        frame("restart" if iteration else "workspace")
        if not iteration:
            update("conflict")
            report.update(conflict=True, incoming=self.tip, local=self.local)
            ask("conflict", "cancel-review")
            self.primary(hwnd, out, "cancel-review", scale)
            frame("cancelled")
            if self.state() != self.expected_conflict:
                raise RuntimeError("Cancel modified the pending rebase")
            ask("cancelled", "abort-review")
            click(hwnd, 84, 802)
            self.wait_for(lambda: self.git(self.repo, "branch", "--show-current") == "main")
            ready("aborted")
            if self.state() != self.initial or (self.repo / self.file).read_bytes() != self.local_text:
                raise RuntimeError("Abort did not restore the initial state")
            report.update(cancel=True, abort=True)
            update("second")
            return
        if self.state() != self.expected_conflict:
            raise RuntimeError("Closing Rivet changed the rebase")
        self.primary(hwnd, out, "restart", scale)
        time.sleep(0.7)
        frame("editor")
        click(hwnd, 179, 812)
        frame("incoming")
        click(hwnd, 75, 812)
        frame("restored")
        click(hwnd, 75, 812)
        frame("result")
        if self.state() != self.expected_conflict:
            raise RuntimeError("Preview changed the work tree or the index")
        click(hwnd, 1352, 812)
        time.sleep(1.4)
        ready("staged")
        if (self.repo / self.file).read_bytes() != self.local_text or self.git(self.repo, "ls-files", "-u"):
            raise RuntimeError("The replayed version was not staged")
        if self.git(self.repo, "rev-parse", "HEAD") != self.tip:
            raise RuntimeError("Applying a resolution advanced HEAD")
        self.primary(hwnd, out, "staged", scale)
        self.wait_for(lambda: self.git(self.repo, "branch", "--show-current") == "main")
        ready("resumed")
        report.update(restart=True, preview=True, staged=True, resumed=True, updated=self.expected)

    def verify_recovery(self, after, report):
        if after != self.oracle_state() or self.git(self.repo, "rev-parse", "HEAD") != self.expected:
            raise RuntimeError("The result differs from git rebase --continue")
        if (self.repo / "binary.dat").read_bytes() != b"\0abcd" or (self.repo / "src/local.txt").read_bytes() != b"untracked\n":
            raise RuntimeError("Recovery lost untracked files")
        report.update(oracle=True, untracked=True)
