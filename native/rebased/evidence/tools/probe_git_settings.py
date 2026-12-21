"""Exercise the native Git preferences against a local remote without network access."""
import shutil
import subprocess
import time

from PIL import Image, ImageChops

from probe_workspace import click, key


class GitOptions:
    def __init__(self, repo, root, env):
        self.repo = repo
        self.env = env
        env["GIT_ALLOW_PROTOCOL"] = "file"
        env["GIT_TERMINAL_PROMPT"] = "0"
        self.binary = shutil.which("git")
        if not self.binary:
            raise RuntimeError("The Git fixture requires Git on PATH")
        remote = root / "team"
        remote.mkdir()
        for args in [
            ["init", "-q", "-b", "seed"],
            ["config", "core.hooksPath", str(root / "no-hooks")],
            ["config", "user.name", "Fixture"],
            ["config", "user.email", "test@example.invalid"],
            ["config", "commit.gpgSign", "false"],
            ["config", "core.autocrlf", "false"],
            ["fetch", "-q", repo.as_posix(), "main"],
            ["switch", "-q", "-c", "updates", "FETCH_HEAD"],
        ]:
            self.git(remote, *args)
        (remote / "team.txt").write_bytes(b"Remote changes\n")
        self.git(remote, "add", "team.txt")
        self.git(remote, "commit", "-q", "-m", "Update team")
        self.tip = self.git(remote, "rev-parse", "HEAD")
        self.git(remote, "switch", "-q", "--detach", "HEAD")
        self.git(remote, "commit", "-q", "--allow-empty", "-m", "Separate release")
        self.git(remote, "tag", "team-v1")
        self.release = self.git(remote, "rev-parse", "HEAD")
        self.git(remote, "switch", "-q", "updates")
        self.git(repo, "remote", "add", "team", remote.as_posix())
        self.git(repo, "config", "branch.main.remote", "team")
        self.git(repo, "config", "branch.main.merge", "refs/heads/updates")
        self.head = self.git(repo, "rev-parse", "HEAD")

    def git(self, folder, *args):
        return subprocess.check_output([self.binary, *args], cwd=folder, env=self.env).decode().strip()

    @staticmethod
    def confirm(hwnd, out, name, scale):
        with Image.open(out / (name + ".png")) as shot:
            target = tuple(round(v * scale) for v in (285, 755, 376, 779))
            colors = {c: n for n, c in shot.crop(target).convert("RGB").getcolors(50000)}
            if colors.get((38, 40, 44), 0) < 500 * scale**2:
                raise RuntimeError("No remote target above the confirmation row")
            box = tuple(round(v * scale) for v in (43, 748, 133, 820))
            button = shot.crop(box).convert("RGB")
            points = [(x, y) for y in range(button.height) for x in range(button.width)
                      if button.getpixel((x, y)) == (56, 113, 225)]
            if len(points) < 650 * scale**2:
                raise RuntimeError("No primary action in the remote review")
            x, y = (round(sum(axis) / len(points) / scale) for axis in zip(*points))
            click(hwnd, 43 + x, 748 + y)

    def exercise(self, config, out, hwnd, scale, frame, pick, select_page, type_text, iteration, report):
        def values():
            return dict(line.split("=", 1) for line in config.read_text(encoding="utf8").splitlines() if "=" in line)

        def notice(name, warning):
            with Image.open(out / (name + ".png")) as image:
                box = tuple(round(v * scale) for v in (530, 184, 1134, 266))
                colors = image.crop(box).convert("RGB").getcolors(1000000)
                if warning:
                    return sum(n for n, (r, g, b) in colors if r > 160 and r > g + 43 and r > b + 35)
                return sum(n for n, (r, g, b) in colors if g > 100 and g > r + 25 and g > b + 12)

        def test(name):
            pick(839, 98)
            time.sleep(0.7)
            frame(name)

        def apply():
            pick(831, 669)
            time.sleep(0.7)

        select_page("git executable", False)
        frame("git-" + str(iteration))
        expected = dict(git_executable=self.binary, update_method="rebase", fetch_tags="always")
        if not iteration:
            test("auto")
            pick(548, 98)
            type_text("?")
            test("invalid")
            apply()
            frame("rejected")
            if values().get("git_executable"):
                raise RuntimeError("An invalid Git program was saved")
            pick(565, 98)
            key(hwnd, 0x23)
            key(hwnd, 0x08)
            type_text(self.binary)
            test("explicit")
            pick(581, 263)
            pick(462, 322)
            frame("modes")
            for _ in range(3):
                key(hwnd, 0x28)
            key(hwnd, 0x0D)
            frame("selected")
            apply()
            frame("applied")
            options = {k: values().get(k) for k in expected}
            if options != expected:
                raise RuntimeError(f"Unexpected Git options {options}")
            if min(notice("auto", False), notice("explicit", False), notice("invalid", True)) < 65:
                raise RuntimeError("Missing Git executable test feedback")
            pick(519, 263)
            frame("draft-merge")
            pick(754, 669)
            frame("cancelled")
            if values().get("update_method") != "rebase":
                raise RuntimeError("Cancel changed the saved method")
            report.update(auto=True, invalid=True, explicit=True, apply=True, cancel=True)
            return
        if any(values().get(k) != v for k, v in expected.items()):
            raise RuntimeError("Git settings did not restore")
        test("restart")
        if notice("restart", False) < 65:
            raise RuntimeError("Could not test the saved Git path")
        pick(754, 669)
        frame("workspace")
        click(hwnd, 55, 21)
        frame("main-menu")
        key(hwnd, 0x24)
        for _ in range(4):
            key(hwnd, 0x28)
        frame("choose-git")
        key(hwnd, 0x0D)
        frame("git-menu")
        key(hwnd, 0x24)
        key(hwnd, 0x28)
        key(hwnd, 0x28)
        key(hwnd, 0x0D)
        frame("review")
        if self.git(self.repo, "tag", "--list"):
            raise RuntimeError("Opening Fetch changed tags")
        self.confirm(hwnd, out, "review", scale)
        for _ in range(60):
            if self.git(self.repo, "tag", "--list") == "team-v1":
                break
            time.sleep(0.15)
        time.sleep(0.6)
        frame("fetched")
        if self.git(self.repo, "tag", "--list") != "team-v1":
            raise RuntimeError("Missing fetched tag")
        if self.git(self.repo, "rev-parse", "refs/remotes/team/updates") != self.tip:
            raise RuntimeError("The tracking branch did not advance")
        if self.git(self.repo, "rev-parse", "HEAD") != self.head:
            raise RuntimeError("Fetch moved the local branch")
        if self.git(self.repo, "rev-parse", "refs/tags/team-v1") != self.release or self.release == self.tip:
            raise RuntimeError("Fetch did not include the independent release tag")
        report.update(restart=True, fetch=True, tracking=self.tip, tag="team-v1", tag_oid=self.release)

    def prepare_update(self, config, root):
        from probe_project import setup

        def prepare(folder):
            self.git(folder, "config", "pull.rebase", "false")
            self.git(folder, "config", "pull.ff", "true")
            self.git(folder, "add", "src/main.rs")
            self.git(folder, "commit", "-q", "-m", "Local work")

        with config.open("a") as stream:
            stream.write("update_method=rebase\nshortcut=menu.update=F7\n")
        prepare(self.repo)
        self.local = self.git(self.repo, "rev-parse", "HEAD")
        oracle = root / "oracle"
        oracle.mkdir()
        other, self.oracle_state, base = setup(oracle, self.env)
        if base != self.head:
            raise RuntimeError("The Git oracle started on a different commit")
        self.git(other, "remote", "add", "team", (root / "team").as_posix())
        prepare(other)
        if self.git(other, "rev-parse", "HEAD") != self.local:
            raise RuntimeError("The two local branches did not start with the same changes")
        self.git(other, "pull", "--quiet", "--rebase", "team", "updates")
        self.expected = self.git(other, "rev-parse", "HEAD")
        if self.git(other, "rev-parse", "HEAD^") != self.tip:
            raise RuntimeError("The Git oracle did not rebase on the remote branch")
        self.before_files = {p: (self.repo / p).read_bytes() for p in ("src/main.rs", "src/local.txt", "binary.dat")}

    def update(self, out, hwnd, scale, frame, pick, report):
        pick(754, 669)
        frame("workspace")
        click(hwnd, 20, 112)
        time.sleep(0.7)
        frame("before-tree")
        key(hwnd, 0x76)
        frame("update")
        if self.git(self.repo, "rev-parse", "HEAD") != self.local:
            raise RuntimeError("The review changed HEAD before confirmation")
        self.confirm(hwnd, out, "update", scale)
        for _ in range(80):
            if self.git(self.repo, "rev-parse", "HEAD") == self.expected and self.git(self.repo, "branch", "--show-current") == "main":
                break
            time.sleep(0.2)
        time.sleep(1)
        frame("updated")
        if self.git(self.repo, "rev-parse", "HEAD") != self.expected or self.git(self.repo, "branch", "--show-current") != "main":
            raise RuntimeError("The update did not match native Git")
        if self.git(self.repo, "config", "pull.rebase") != "false":
            raise RuntimeError("Update changed the Git preference of the repository")
        click(hwnd, 20, 112)
        time.sleep(0.7)
        frame("after-tree")
        with Image.open(out / "before-tree.png") as before, Image.open(out / "after-tree.png") as after:
            area = tuple(round(v * scale) for v in (100, 209, 225, 230))
            delta = ImageChops.difference(before.crop(area), after.crop(area)).convert("L")
            changed = sum(delta.histogram()[25:])
            if changed < 80 * scale**2:
                raise RuntimeError(f"The Project tree did not show the new file ({changed})")
        report.update(review=True, update=True, upstream="team/updates", tracking=self.tip,
                      local=self.local, updated=self.expected, project_delta=changed)

    def verify_update(self, state, report):
        if state != self.oracle_state():
            raise RuntimeError("HEAD, index, status or tracked changes differ from native Git")
        if (self.repo / "team.txt").read_bytes() != b"Remote changes\n":
            raise RuntimeError("The incoming file is missing")
        if any((self.repo / p).read_bytes() != v for p, v in self.before_files.items()):
            raise RuntimeError("Update lost local files")
        report.update(oracle=True, local_preserved=True)
