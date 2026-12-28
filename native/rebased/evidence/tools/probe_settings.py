"""Exercise appearance previews and settings transactions in an isolated Windows profile."""
import ctypes
from ctypes import wintypes
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import time

from PIL import Image, ImageChops
from probe_dock import window_for, capture
from probe_workspace import click, key, drag
from probe_project import setup


def check_inspection_frames(out, scale):
    def crop(name, box):
        with Image.open(out / (name + ".png")) as image:
            return image.crop(tuple(round(v * scale) for v in box)).convert("RGB")

    notices = {}
    for name, color in (("weak-subject", (111, 115, 122)), ("error-blank", (229, 90, 90))):
        notice = crop(name, (50, 762, 348, 783))
        if sum(n for n, rgb in notice.getcolors(65536) if rgb == color) < 20 * scale ** 2:
            raise RuntimeError(f"Missing severity color in {name}")
        notices[name] = notice
    for name, original in (("fallback", "weak-subject"), ("restored", "error-blank")):
        if ImageChops.difference(notices[original], crop(name, (50, 762, 348, 783))).getbbox():
            raise RuntimeError(f"Unexpected inspection after changing the blank line rule in {name}")

    for name, start, selected in (("notice-settings", 209, 0), ("subject-settings", 209, 2),
                                  ("commit-subject", 257, 2)):
        rows = crop(name, (785, start, 787, start + 49))
        colors = [rows.getpixel((0, round(i * 24 * scale))) for i in range(3)]
        if colors[selected] == colors[1] or colors[2 - selected] != colors[1]:
            raise RuntimeError(f"Incorrect rule selected in {name}")
    def option_text(name, offset):
        values = []
        for x, y, width in ((917, 200, 94), (947, 236, 29)):
            area = crop(name, (x, y + offset, x + width, y + offset + 18))
            mask = area.convert("L").point(lambda v: 255 if v > 112 else 0)
            if not mask.getbbox():
                raise RuntimeError(f"Missing option text in {name}")
            values.append(mask.crop(mask.getbbox()))
        return values

    expected = option_text("subject-settings", 0)
    if option_text("commit-subject", 47.5) != expected:
        raise RuntimeError("Subject severity or margin changed after restart")


def exercise(exe, out, root, mode):
    config = root / "settings.txt"
    config.write_text("theme=dark\nenable_indexing=false\nlog_in_editor=true\n")
    env = dict(os.environ, REBASED_CONFIG=str(config), REBASED_START="settings",
               GIT_OPTIONAL_LOCKS="0", GIT_AUTHOR_DATE="2023-11-15T12:00:00Z",
               GIT_COMMITTER_DATE="2023-11-15T12:00:00Z")
    for name in ("REBASED_TERMINAL_COMMAND", "REBASED_PANIC_ON_START", "REBASED_REPO",
                 "GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR"):
        env.pop(name, None)
    repo, state, head = setup(root, env)
    if mode == "--editor":
        for name in ("sample.rs", "second.rs"):
            (repo / name).write_bytes(b"\n")
    if mode == "--reader":
        sample = repo / "sample.rs"
        original = b"pub fn greet() {}\npub fn build() {}\npub fn main() {}\n"
        sample.write_bytes(original)
        sample.chmod(0o444)
        editable = repo / "writable.rs"
        editable.write_bytes(original)
    if mode == "--diff-theme":
        with config.open("a") as stream:
            stream.write("theme_id=Islands Dark\ncolor_scheme=Darcula\nlog_preview=true\n")
    if mode == "--git-recovery":
        from probe_recovery import Recovery
        recovery = Recovery(repo, root, env)
        recovery.prepare(config, root, state)
    if mode in ("--git-options", "--git-update"):
        from probe_git_settings import GitOptions
        git_options = GitOptions(repo,root,env)
        if mode == "--git-update":
            git_options.prepare_update(config,root)
    if mode == "--layout":
        for number in range(1970, 2000):
            subprocess.run(["git", "commit", "--quiet", "--allow-empty", "-m", f"commit {number:06}"],
                           cwd=repo, env=env, check=True)
        head = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=repo, env=env).decode().strip()
    signed = mode == "--log-signed"
    if signed or mode == "--log":
        def git(*args):
            return subprocess.check_output(["git", *args], cwd=repo, env=env)

        git("switch", "-c", "topic")
        (repo / "feature.txt").write_bytes(b"Change from topic\n")
        git("add", "feature.txt")
        git("commit", "-m", "Add the example feature")
        git("switch", "main")
        (repo / "main-only.txt").write_bytes(b"Change from main\n")
        git("add", "main-only.txt")
        if signed:
            keygen = shutil.which("ssh-keygen") or Path(shutil.which("git")).parents[1] / "usr/bin/ssh-keygen.exe"
            keyfile = root / "test-key"
            subprocess.run([keygen, "-q", "-t", "ed25519", "-N", "", "-C", "fixture", "-f", keyfile], env=env, check=True)
            allowed = root / "allowed-signers"
            allowed.write_text("test@example.invalid " + keyfile.with_suffix(".pub").read_text(), encoding="ascii")
            git("config", "gpg.format", "ssh")
            git("config", "gpg.ssh.allowedSignersFile", allowed.as_posix())
            git("config", "user.signingKey", keyfile.as_posix())
            git("commit", "-S", "-m", "#42 Document main")
            if git("log", "-1", "--format=%G?").strip() != b"G":
                raise RuntimeError("Git did not verify the temporary fixture signature")
        else:
            git("commit", "-m", "Document main")
        env["GIT_AUTHOR_DATE"] = "2001-02-03T12:00:00Z"
        git("merge", "--no-ff", "-m", "Merge topic", "topic")
        git("tag", "v1.0")
        git("branch", "release")
        head = git("rev-parse", "HEAD").decode().strip()
    if mode == "--font-scroll":
        with config.open("a") as file:
            file.write("scheme_font=true=20=12=false=false=Islands Dark=JetBrains Mono\n")
    if mode == "--typography":
        sample = repo / "sample.rs"
        original = b'pub fn greet() {}\npub fn build() {}\npub fn main() {}\n'
        sample.write_bytes(original)
        with config.open("a") as file:
            file.write("scheme_rgb=console.background=223355=Islands Dark\n")
            file.write("scheme_rgb=console.foreground=E3E5F7=Islands Dark\n")
    if mode == "--images":
        sample = repo / "sample.png"
        original = (Path(__file__).parents[1]/"screenshots/m0-rebased-logo.png").read_bytes()
        sample.write_bytes(original)
        (repo / "z-broken.png").write_bytes(original[:33])
        jpeg = Path(__file__).resolve().parents[4]/"platform/platform-tests/testData/ui/jetbrains_logo.jpg"
        (repo / "z-picture.jpg").write_bytes(jpeg.read_bytes())

        def palette_fixture(code):
            pixels = 2048*2048
            header = struct.pack("<2sIHHI",b"BM",62+pixels,0,0,62)
            dib = struct.pack("<IiiHHIIiiII",40,2048,2048,1,8,0,pixels,0,0,2,0)
            palette = bytes(4)+bytes.fromhex(code)[::-1]+bytes(1)
            return header+dib+palette+bytes([1])*pixels

        planes = ("902050","226699","903C11")
        for i,code in enumerate(planes):
            (repo/f"z-zoom-{i}.bmp").write_bytes(palette_fixture(code))
        with config.open("a") as file:
            for color_key, color in (("WHITE_CELL_COLOR","D3DEEA"),("BLACK_CELL_COLOR","8FA0B5"),("GRID_LINE_COLOR","71C6A3")):
                file.write(f"scheme_rgb=IMAGES_{color_key}={color}=Islands Dark\n")
    if mode == "--colors":
        sample = repo / "sample.rs"
        original = b'pub fn greet() { let answer = 42; let msg = "Hi"; }\nfn main() { let value = true; }\n'
        sample.write_bytes(original)
    if mode == "--textmate":
        bundle = root / "语法=Cedar"
        bundle.mkdir()
        data = {
            "package.json": {"displayName": "Cedar", "main": "unused.js", "contributes": {
                "languages": [{"id": "cedar", "extensions": [".cedar"], "aliases": ["Cedar"]}],
                "grammars": [{"language": "cedar", "path": "syntax.json"}],
                "snippets": [{"language": "cedar", "path": "snippets.json"}]}},
            "syntax.json": {"scopeName": "source.cedar", "patterns": [
                {"match": "leaf", "name": "keyword.control"},
                {"match": "apple", "name": "string.unquoted"},
                {"match": "(?=look)", "name": "keyword.other"}]},
            "snippets.json": {"Greet": {"prefix": "greet", "body": "leaf hello($0)"}},
        }
        for name, contents in data.items():
            (bundle/name).write_text(json.dumps(contents), encoding="utf8")
        blocked = root / "unreadable"
        blocked.mkdir()
        (blocked/"package.json").write_text(json.dumps({"contributes":{"grammars":[
            {"language":"other", "path":"../outside.json"}]}}))
        sample = repo / "sample.cedar"
        original = b"\nleaf apple leaf apple leaf apple\n"
        sample.write_bytes(original)
    if mode == "--languages":
        sample = repo / "sample.txt"
        language_bytes = 'fn greet() { let value = 7; } // 中文\nlet v = "hello";\n'.encode()
        sample.write_bytes(language_bytes)
    if mode == "--build":
        script = repo / "Cargo.toml"
        script.write_bytes(b"[workspace]\nmembers = []\n")
    if mode == "--integrations":
        declaration = repo / ".idea/externalDependencies.xml"
        declaration.parent.mkdir()
        declaration.write_text('<project><component name="ExternalDependencies">'
                               '<plugin id="org.jetbrains.plugins.github" min-version="243" max-version="251.*"/>'
                               '<plugin id="vendor.fixture"/></component></project>', encoding="utf8")
        original_xml = declaration.read_bytes()
    if mode == "--reset":
        def reset_git(*args):
            return subprocess.check_output(["git", *args], cwd=repo, env=env)

        (repo / "README.md").write_bytes(b"# Second revision\n")
        reset_git("commit", "-m", "Edit project title", "--", "README.md")
        tip = reset_git("rev-parse", "HEAD").decode().strip()
        (repo / "docs/notes.md").write_bytes(b"# Staged notes\n")
        reset_git("add", "--", "docs/notes.md")
        saved_files = {p: (repo / p).read_bytes() for p in ("README.md", "docs/notes.md", "src/main.rs", "binary.dat", "src/local.txt")}
    rebase_modes = ("--rebase", "--rebase-conflict", "--rebase-successive", "--reword")
    repositories = mode in ("--repositories", "--repository-jump", "--repository-refs")
    if repositories:
        from probe_multi import Repositories
        roots = Repositories(root, env, config, mode == "--repository-jump")
    if mode in rebase_modes:
        from probe_rebase import RebaseFixture
        rebase = RebaseFixture(repo, env, head, mode)
    if mode == "--rollback":
        source = repo / "src/main.rs"
        staged = subprocess.check_output(["git", "show", "HEAD:src/main.rs"], cwd=repo, env=env) + b"// staged\n"
        source.write_bytes(staged)
        subprocess.check_call(["git", "add", "--", "src/main.rs"], cwd=repo, env=env)
        kept = staged + b"// keep this edit\n"
        local = kept + b"// discard this edit\n// discard another edit\n"
        source.write_bytes(local)
    before = state()
    user = ctypes.windll.user32
    report = dict(head=head, dpi=192, client=[2880, 1704])

    def settings():
        return dict(line.split("=", 1) for line in config.read_text(encoding="utf-8").splitlines() if "=" in line)

    runs = 1 if repositories or mode in ("--layout", "--font-scroll", "--git-update", "--patch", "--rollback", "--git-files", "--rebase", "--reword") else 2
    for iteration in range(6 if mode == "--panes" else runs):
        app_env = env
        if repositories:
            app_env = dict(env, REBASED_START="repositories")
        if mode in rebase_modes:
            app_env = dict(env, REBASED_START="log")
        if mode in ("--patch", "--reset", "--rollback", "--git-files", "--commit-dialog"):
            app_env = dict(env, REBASED_START="log" if mode == "--reset" else "status")
        if mode == "--panes":
            placement = ("bottom", "right", "tool")[iteration % 3]
            config.write_text("theme=dark\nenable_indexing=false\nlog_branches=true\n"
                              + ("log_in_editor=false\n" if placement == "tool" else
                                 "log_in_editor=true\nlog_preview=true\nlog_preview_right="
                                 + str(placement == "right").lower() + "\n"))
            app_env = dict(env, REBASED_START="status")
        if mode == "--diff-theme":
            trace = root / f"git-{iteration}.jsonl"
            app_env = dict(env, GIT_TRACE2_EVENT=trace.as_posix())
        process = subprocess.Popen([exe, repo], env=app_env)
        hwnd = None
        try:
            for _ in range(250):
                hwnd = window_for(process.pid)
                if hwnd or process.poll() is not None:
                    break
                time.sleep(0.1)
            if not hwnd:
                raise RuntimeError("No test window")
            user.ShowWindowAsync(hwnd, 3)
            time.sleep(2.4)
            last_state = None
            for attempt in range(60):
                if process.poll() is not None or window_for(process.pid) != hwnd:
                    raise RuntimeError("The test window closed during startup")
                scale = user.GetDpiForWindow(hwnd) / 96
                client, outer = wintypes.RECT(), wintypes.RECT()
                if not user.GetClientRect(hwnd, ctypes.byref(client)):
                    raise RuntimeError("No client area")
                w, h = round(1440*scale), round(852*scale)
                responsive = bool(user.SendMessageTimeoutW(hwnd, 0, 0, 0, 3, 300, None))
                state_now = (client.right, client.bottom, scale, responsive)
                if state_now != last_state:
                    print("startup", iteration, attempt, state_now, flush=True)
                if responsive:
                    if (client.right, client.bottom) == (w, h) and state_now == last_state:
                        break
                    if (client.right, client.bottom) == (w, h):
                        last_state = state_now
                        time.sleep(0.2)
                        continue
                    if attempt >= 4 and user.IsZoomed(hwnd):
                        user.ShowWindowAsync(hwnd, 9)
                    elif attempt >= 5 and user.GetWindowRect(hwnd, ctypes.byref(outer)):
                        width = w + outer.right - outer.left - client.right
                        height = h + outer.bottom - outer.top - client.bottom
                        if not user.SetWindowPos(hwnd,0,0,0,width,height,0x0016):
                            raise RuntimeError("Could not resize the test window")
                last_state = state_now
                time.sleep(0.5)
            else:
                raise RuntimeError(f"Rivet did not become ready: {last_state}, expected {(w, h)}")

            def capture_ready(path, attempts):
                for attempt in range(attempts):
                    if window_for(process.pid) != hwnd or user.IsHungAppWindow(hwnd):
                        raise RuntimeError("Window stopped responding")
                    try:
                        capture(hwnd, path, process.pid)
                        return
                    except (subprocess.CalledProcessError, subprocess.TimeoutExpired, RuntimeError):
                        if attempt + 1 == attempts or window_for(process.pid) != hwnd:
                            raise
                        if user.IsIconic(hwnd):
                            user.ShowWindow(hwnd, 4)
                        user.InvalidateRect(hwnd, None, False)
                        time.sleep(min(0.4 * (attempt + 1), 1.5))

            capture_ready(out / f"ready-{iteration}.png", 8)

            def frame(name):
                capture_ready(out / (name + ".png"), 4)
                with Image.open(out / (name + ".png")) as im:
                    if im.size != (1440 * scale, 852 * scale):
                        raise RuntimeError("Expected 1440 x 852 logical pixels")
                    background = im.getpixel((int(750*scale), int(102*scale)))[:3]
                print(name, background, flush=True)
                return background

            def pick(x, y):
                click(hwnd, 276+x, 79+y)

            def type_text(text):
                for char in text:
                    user.PostMessageW(hwnd, 0x102, ord(char), 1)
                time.sleep(0.55)

            def select_page(page, clear):
                if clear:
                    key(hwnd, 0x1B)
                for _ in range(4):
                    pick(78, 64)
                    time.sleep(0.35)
                    frame("search-focus")
                    with Image.open(out / "search-focus.png") as shot:
                        box = tuple(round(v * scale) for v in (280, 126, 516, 156))
                        colors = {c: n for n, c in shot.crop(box).convert("RGB").getcolors(500000)}
                        if colors.get((56, 113, 225), 0) > 120 * scale**2:
                            break
                else:
                    raise RuntimeError(f"Settings search did not take focus before opening {page}")
                type_text(page)

            def open_sample(y=220):
                layout = config.with_suffix(".editor.dock.json")
                project_visible = False
                if layout.exists():
                    left = json.loads(layout.read_bytes())["left_dock"]
                    pane = left["panel"]
                    active = pane["info"]["tabs"]["active_index"]
                    project_visible = left["open"] and pane["children"][active]["panel_name"] == "RivetProject"
                if not project_visible:
                    click(hwnd, 20, 112)
                click(hwnd, 138, y, twice=True)
                user.PostMessageW(hwnd, 0x200, 0, round(710*scale) | (round(461*scale) << 16))
                time.sleep(0.8)

            if mode == "--diff-theme":
                from probe_diff_theme import exercise_theme
                exercise_theme(hwnd, out, scale, frame, pick, iteration, report, settings, trace)
                continue

            if mode == "--git-recovery":
                recovery.exercise_recovery(out, hwnd, scale, frame, pick, iteration, report)
                continue

            if mode == "--git-update":
                git_options.update(out,hwnd,scale,frame,pick,report)
                continue

            if mode == "--git-options":
                git_options.exercise(config,out,hwnd,scale,frame,pick,select_page,type_text,iteration,report)
                continue

            if mode == "--images":
                def snapshot(name):
                    with Image.open(out/(name+".png")) as im:
                        return im.convert("RGB")

                def mask(im, color):
                    channels = [band.point([255 if i == v else 0 for i in range(256)])
                                for band,v in zip(im.split(),bytes.fromhex(color))]
                    return ImageChops.darker(channels[0],ImageChops.darker(channels[1],channels[2]))

                def count(im,color):
                    return mask(im,color).histogram()[255]

                def changes(first, second, box):
                    diff = ImageChops.difference(snapshot(first).crop(box),snapshot(second).crop(box))
                    return sum(diff.convert("L").histogram()[26:])

                select_page("images",False)
                frame("images-"+str(iteration))
                background = "274359"
                if not iteration:
                    pick(644,189)
                    frame("picker")
                    type_text(background)
                    key(hwnd,0x0D)
                    frame("custom")
                    if count(snapshot("custom"),background)<54000:
                        raise RuntimeError("The image background did not preview")
                    pick(831,669)
                if "scheme_rgb=IMAGES_BACKGROUND=274359=Islands Dark" not in config.read_text(encoding="utf8"):
                    raise RuntimeError("The image scheme did not persist")
                pick(754,669)
                open_sample()
                label = "photo-"+str(iteration)
                frame(label)
                photo = snapshot(label)
                box = mask(photo,background).getbbox()
                if not box or box[2]-box[0] < 600 or box[3]-box[1] < 300:
                    raise RuntimeError(f"Missing image background in the Project editor {box}")
                x,y = box[0]/scale,box[1]/scale-17

                def tool(offset,name):
                    click(hwnd,x+offset,y)
                    user.PostMessageW(hwnd,0x200,0,(box[0]+box[2])//2 | (((box[1]+box[3])//2)<<16))
                    time.sleep(0.28)
                    frame(name)

                if not iteration:
                    tool(19,"chess")
                    tiled = snapshot("chess").crop(box)
                    counts = [count(tiled,code) for code in ("D3DEEA","8FA0B5")]
                    if min(counts)<2200 or settings().get("image_chessboard")!="true":
                        raise RuntimeError(f"Missing transparency cells {counts}")
                    tool(47,"grid")
                    if settings().get("image_grid")!="true" or count(snapshot("grid").crop(box),"71C6A3")>100:
                        raise RuntimeError("Grid must wait until zoom reaches 300%")
                    tool(88,"twice")
                    tool(88,"four")
                    lines = count(snapshot("four").crop(box),"71C6A3")
                    if lines < 35000 or changes("grid","twice",box)<12000:
                        raise RuntimeError(f"Zoom or pixel grid failed {lines}")
                    center=((box[0]+box[2])/(2*scale),(box[1]+box[3])/(2*scale))
                    drag(hwnd,center,(center[0]+115,center[1]-124))
                    frame("panned")
                    moved=changes("four","panned",box)
                    if moved<15000:
                        raise RuntimeError("Dragging did not move the enlarged picture")
                    tool(116,"smaller")
                    if count(snapshot("smaller").crop(box),"71C6A3")>100:
                        raise RuntimeError("Grid remained visible at 200%")
                    tool(144,"actual")
                    if changes("grid","actual",box)>200:
                        raise RuntimeError("Actual Size did not restore the picture")
                    tool(88,"enlarged")
                    tool(172,"fit")
                    if changes("grid","fit",box)>200:
                        raise RuntimeError("Fit did not restore the initial view")
                    report.update(apply=True,zoom=True,fit=True,actual=True,checker_pixels=counts,
                                  grid_pixels=lines,pan_pixels=moved)
                else:
                    if any(settings().get(k)!="true" for k in ("image_grid","image_chessboard")):
                        raise RuntimeError("Image preferences did not restore")
                    if min(count(photo.crop(box),code) for code in ("D3DEEA","8FA0B5"))<2200:
                        raise RuntimeError("Saved transparency colors did not restore")
                    click(hwnd,138,244,twice=True)
                    frame("broken")
                    if count(snapshot("broken").crop(box),background)>1000:
                        raise RuntimeError("A truncated PNG retained the previous preview")
                    click(hwnd,138,268,twice=True)
                    frame("jpeg")
                    new_area = snapshot("jpeg").crop(box)
                    pixels = new_area.width*new_area.height - count(new_area,background)
                    if abs(pixels - 400*400*scale**2)>5000:
                        raise RuntimeError(f"Wrong JPEG dimensions {pixels}")
                    click(hwnd,138,220,twice=True)
                    frame("back")
                    if changes(label,"back",box)>200:
                        raise RuntimeError("Returning to the PNG changed its view")
                    report.update(restart=True,invalid=True,jpeg_pixels=pixels,tabs=True)
                    for i,code in enumerate(planes):
                        click(hwnd,138,292+i*24,twice=True)
                        name = "plane-"+str(i)
                        frame(name)
                        if count(snapshot(name).crop(box),code)<1000000:
                            raise RuntimeError(f"Missing test plane {i}")
                        if i==0:
                            tool(144,"large-actual")
                    click(hwnd,138,292,twice=True)
                    time.sleep(0.6)
                    frame("large-restored")
                    if changes("large-actual","large-restored",box)>200:
                        raise RuntimeError("Large image tab did not restore its zoom")
                    if count(snapshot("large-restored").crop(box),planes[0]) < 0.95*new_area.width*new_area.height:
                        raise RuntimeError("Large image did not fill the viewport at actual size")
                    report.update(bmp=True,large_tabs=True)
                for i,code in enumerate(planes):
                    if (repo/f"z-zoom-{i}.bmp").read_bytes()!=palette_fixture(code):
                        raise RuntimeError("Preview changed a test plane")
                if (repo/"z-picture.jpg").read_bytes() != jpeg.read_bytes():
                    raise RuntimeError("Preview changed the JPEG")
                if sample.read_bytes()!=original or (repo/"z-broken.png").read_bytes()!=original[:33]:
                    raise RuntimeError("Preview modified an image")
                continue

            if mode == "--font-scroll":
                select_page("color scheme font", False)
                pos = wintypes.POINT(round(975*scale), round(384*scale))
                user.PostMessageW(hwnd,0x200,0,pos.x | (pos.y<<16))
                if not user.ClientToScreen(hwnd, ctypes.byref(pos)):
                    raise RuntimeError("No preview area")
                def scroll(axis, ticks):
                    for _ in range(abs(ticks)):
                        amount = 120 if ticks>0 else -120
                        user.PostMessageW(hwnd,axis,(amount&0xffff)<<16,(pos.x&0xffff)|(pos.y<<16))
                        time.sleep(0.06)
                    time.sleep(0.9)
                def area(name, rect):
                    with Image.open(out/(name+".png")) as image:
                        return image.crop(tuple(round(v*scale) for v in rect)).convert("RGB")
                def changes(first, second, rect):
                    diff = ImageChops.difference(area(first,rect),area(second,rect)).convert("L")
                    return sum(diff.histogram()[26:])
                frame("initial")
                scroll(0x20E,4)
                frame("right")
                scroll(0x20E,-4)
                frame("left")
                scroll(0x20A,-4)
                frame("down")
                scroll(0x20A,4)
                frame("up")
                preview = (896,265,1132,652)
                controls = (560,239,874,498)
                horizontal = changes("initial","right",preview)
                vertical = changes("left","down",preview)
                if min(horizontal,vertical)<2500:
                    raise RuntimeError(f"Preview did not move on both axes {horizontal} {vertical}")
                if any(changes("initial",name,controls)>30 for name in ("right","down","up")):
                    raise RuntimeError("Font controls moved with the preview")
                if changes("initial","up",preview)>150:
                    raise RuntimeError("The sample did not return to the start")
                report.update(horizontal=horizontal,vertical=vertical,restored=True,fixed_controls=True)
                continue

            if mode == "--keymap":
                def key_area(name, rect):
                    x, y, w, h = rect
                    box = (276+x,79+y,276+x+w,79+y+h)
                    with Image.open(out/(name+".png")) as shot:
                        return shot.crop(tuple(round(v*scale) for v in box)).convert("RGB")

                def changed(first, second, rect):
                    diff = ImageChops.difference(key_area(first,rect), key_area(second,rect))
                    return sum(diff.convert("L").histogram()[32:])

                def overrides():
                    return sorted(line for line in config.read_text(encoding="utf8").splitlines()
                                  if line.startswith("shortcut="))

                def binding(y, vk, name):
                    pick(345,y)
                    key(hwnd,0x0D)
                    frame(name+"-empty")
                    key(hwnd,vk)
                    frame(name+"-key")
                    key(hwnd,0x0D)
                    frame(name)

                def project_open():
                    layout = config.with_suffix(".editor.dock.json")
                    if not layout.exists():
                        return False
                    left = json.loads(layout.read_bytes())["left_dock"]
                    pane = left["panel"]
                    active = pane["info"]["tabs"]["active_index"]
                    return left["open"] and pane["children"][active]["panel_name"]=="RivetProject"

                select_page("keymap",False)
                frame("keymap-"+str(iteration))
                expected = ["shortcut=project=F8","shortcut=settings=F7"]
                if not iteration:
                    pick(345,203)
                    key(hwnd,0x0D)
                    key(hwnd,0x4A)
                    frame("invalid-shortcut")
                    warning = key_area("invalid-shortcut",(228,285,444,165))
                    if sum(n for n,(r,g,b) in warning.getcolors(500000)
                           if r > 160 and r > g+45 and r > b+42) < 100:
                        raise RuntimeError("Reserved single-letter shortcut did not show an error")
                    key(hwnd,0x1B)
                    binding(203,0x76,"settings-f7")
                    binding(333,0x76,"conflict")
                    key(hwnd,0x1B)
                    frame("conflict-cancelled")
                    prompt = (238,272,410,151)
                    if changed("conflict-key","conflict",prompt)>120:
                        raise RuntimeError("Enter confirmed a conflicting shortcut")
                    if changed("conflict","conflict-cancelled",prompt)<1500:
                        raise RuntimeError("Escape did not close the conflict prompt")
                    report.update(invalid=True, conflict_cancel=True)
                    binding(333,0x77,"project-f8")
                    if overrides():
                        raise RuntimeError("Editing wrote the pending keymap")
                    pick(831,669)
                    frame("applied")
                    if overrides()!=expected:
                        raise RuntimeError(f"Unexpected keymap {overrides()}")
                    pick(345,333)
                    key(hwnd,0x2E)
                    frame("removed")
                    pick(754,669)
                    frame("before-project")
                    before_open=project_open()
                    key(hwnd,0x77)
                    time.sleep(1)
                    frame("project-open")
                    if project_open()==before_open:
                        raise RuntimeError("F8 did not toggle Project")
                    key(hwnd,0x76)
                    frame("settings-open")
                    select_page("keymap",False)
                    frame("reopened")
                    if overrides()!=expected:
                        raise RuntimeError("Cancel discarded the applied shortcuts")
                    report.update(project=True,settings=True,apply=True,cancel=True)
                else:
                    if overrides()!=expected:
                        raise RuntimeError("The keymap was lost on restart")
                    pick(411,139)
                    type_text("F8")
                    frame("filter")
                    key(hwnd,0x1B)
                    frame("clear")
                    tree = (275,221,540,282)
                    if changed("filter","clear",tree)<1800 or changed("keymap-1","clear",tree)>120:
                        raise RuntimeError("The shortcut filter did not narrow and restore the action list")
                    report.update(filter=True)
                    binding(333,0x76,"reassign")
                    prompt = key_area("reassign", (493,390,86,86))
                    hits = [(x,y) for y in range(prompt.height) for x in range(prompt.width)
                            if prompt.getpixel((x,y)) == (56,113,225)]
                    if len(hits) < 550 * scale**2:
                        raise RuntimeError("Reassign is not enabled")
                    x, y = (round(sum(axis) / len(hits) / scale) for axis in zip(*hits))
                    pick(493+x,390+y)
                    frame("reassigned")
                    pick(831,669)
                    if overrides()!=["shortcut=project=F7","shortcut=settings="]:
                        raise RuntimeError(f"Reassignment did not remove the old owner {overrides()}")
                    pick(550,101)
                    frame("defaults")
                    pick(669,669)
                    if overrides():
                        raise RuntimeError("The default keymap was not restored")
                    report.update(restart=True,reassign=True,reset=True)
                continue

            def line_pitch(name, rect, color, expected):
                with Image.open(out / (name + ".png")) as image:
                    crop = image.crop(tuple(round(v * scale) for v in rect)).convert("RGB")
                    target = tuple(bytes.fromhex(color))

                    def colored(y):
                        colors = crop.crop((0, y, crop.width, y + 1)).getcolors(crop.width)
                        return sum(n for n, rgb in colors if rgb == target)

                    rows = [y for y in range(crop.height) if colored(y) >= 12]
                starts = [y for i, y in enumerate(rows) if not i or y - rows[i-1] > 6 * scale]
                deltas = [round((b - a) / scale, 1) for a, b in zip(starts, starts[1:])]
                if sum(abs(n - expected) < 1.5 for n in deltas) < 2:
                    raise RuntimeError(f"Line spacing in {name} was {deltas}")
                return next(n for n in deltas if abs(n - expected) < 1.5)

            if mode == "--reader":
                select_page("reader mode" if iteration else "reader ligatures", False)
                frame(f"reader-{iteration}")
                if not iteration:
                    pick(292, 187)
                    pick(292, 217)
                    pick(268, 96)
                    frame("reader-on")
                    with Image.open(out / "reader-on.png") as shot:
                        for y in (266, 296):
                            box = tuple(round(v * scale) for v in (560, y - 6, 575, y + 6))
                            colors = shot.crop(box).convert("RGB").getcolors(4096)
                            if any(b - r > 100 for _, (r, _, b) in colors):
                                raise RuntimeError("A disabled Reader mode option accepted a click")
                    pick(292, 187)
                    pick(292, 217)
                    frame("reader-draft")
                    if settings().get("reader_mode") == "true":
                        raise RuntimeError("Reader mode saved before Apply")
                    pick(831, 669)
                    frame("reader-applied")
                    pick(268, 96)
                    pick(754, 669)
                else:
                    pick(667, 669)
                saved = settings()
                expected = dict(reader_mode="true", reader_ligatures="true", reader_line_spacing="true",
                                ligatures="false", editor_size="13", line_spacing="12")
                for name, value in expected.items():
                    if saved.get(name) != value:
                        raise RuntimeError(f"Expected {name}={value}, got {saved.get(name)}")
                open_sample()

                def measure_source(name, expected):
                    frame(name)
                    report[name] = line_pitch(name, (450, 90, 850, 212), "CF8E6D", expected)

                measure_source(f"reader-source-{iteration}", 25)
                if not iteration:
                    click(hwnd, 138, 244, twice=True)
                    time.sleep(0.8)
                    measure_source("writable", 21)
                else:
                    click(hwnd, 1290, 96)
                    frame("reader-link")
                    pick(268, 96)
                    pick(667, 669)
                    measure_source("reader-disabled", 21)
                    saved = settings()
                    if (saved.get("reader_mode"), saved.get("reader_line_spacing"), saved.get("reader_ligatures")) != ("false", "true", "true"):
                        raise RuntimeError("Disabling Reader mode lost its options")
                    report.update(restart=True, apply=True, cancel=True, header_link=True)
                if sample.read_bytes() != original or editable.read_bytes() != original:
                    raise RuntimeError("Reader mode changed the file")
                continue

            if mode == "--typography":
                def choose_size(value, label):
                    pick(339,231)
                    frame(label+"-sizes")
                    for _ in range(value - 8 + 1):
                        key(hwnd, 0x28)
                    frame(label+"-selection")
                    key(hwnd, 0x0D)
                    frame(label+"-size")

                select_page("color scheme font", False)
                frame("scheme-"+str(iteration))
                if not iteration:
                    pick(269,144)
                    frame("scheme-on")
                    choose_size(18,"editor")
                    select_page("console font",True)
                    frame("inherited")
                    pick(268,144)
                    frame("console-on")
                    choose_size(15,"console")
                    pick(831,669)
                    frame("applied")
                persisted = settings()
                expected = {"scheme_font":"true=18=12=false=false=Islands Dark=JetBrains Mono",
                            "console_font":"true=15=12=false=true=Islands Dark=JetBrains Mono",
                            "editor_font":"JetBrains Mono","editor_size":"13"}
                for name,value in expected.items():
                    if persisted.get(name)!=value:
                        raise RuntimeError(f"{name} was {persisted.get(name)}")
                if iteration:
                    select_page("console font",True)
                    frame("console-restart")
                    pick(268,144)
                    pick(831,669)
                    frame("inherit-after-disable")
                    if settings().get("console_font") != expected["console_font"].replace("true=15","false=15"):
                        raise RuntimeError("The inactive console choice was discarded")
                    pick(268,144)
                    pick(831,669)
                    frame("reenabled")
                    if settings().get("console_font")!=expected["console_font"]:
                        raise RuntimeError("Re-enabling the console discarded its size")
                    report.update(inheritance=True, restart=True)
                pick(667,669)
                open_sample()
                frame("source-"+str(iteration))
                report["source_line"]=line_pitch("source-"+str(iteration),(450,90,850,225),"CF8E6D",29)
                if iteration:
                    click(hwnd, 20, 768)
                    time.sleep(1.5)
                    frame("terminal-ready")
                    for _ in range(4):
                        type_text("echo Typography-0123456789")
                        key(hwnd,0x0D)
                    frame("terminal")
                    report["terminal_line"] = line_pitch("terminal",(42,420,1240,824),"E3E5F7",24)
                if sample.read_bytes()!=original:
                    raise RuntimeError("Changing editor fonts modified the file")
                report.update(default_size=13, scheme_size=18, console_size=15, file_unchanged=True)
                continue

            if mode == "--colors":
                def stored():
                    rows = config.read_text(encoding="utf8").splitlines()
                    return sorted(s for s in rows if s.startswith("scheme_rgb="))

                def pixels(name, code, rect):
                    with Image.open(out/(name+".png")) as image:
                        crop = image.crop(tuple(round(v*scale) for v in rect)).convert("RGB")
                        return dict((rgb,n) for n,rgb in crop.getcolors(1000000)).get(tuple(bytes.fromhex(code)),0)

                def set_color(code, name):
                    pick(644, 189)
                    frame(name+"-picker")
                    type_text(code)
                    frame(name+"-input")
                    key(hwnd, 0x0D)
                    frame(name)
                    if pixels(name, code, (805,215,1135,368)) < 200:
                        raise RuntimeError("The swatch did not adopt " + code)

                preview = (546,498,1120,706)
                editor = (440,114,1070,166)
                expected = ["scheme_rgb=DEFAULT_KEYWORD=F219CC=Islands Dark",
                            "scheme_rgb=console.background=223355=Islands Dark",
                            "scheme_rgb=vcs.unversioned=2BDFAB=Islands Dark"]
                select_page("language defaults", False)
                frame("defaults-"+str(iteration))
                if not iteration:
                    pick(644,189)
                    frame("picker")
                    drag(hwnd, (585,471), (768,471))
                    drag(hwnd, (730,321), (839,338))
                    frame("dragged")
                    with Image.open(out/"dragged.png") as image:
                        def swatch(x):
                            return image.getpixel((round(x*scale),round(548*scale)))[:3]
                        old, new = swatch(569), swatch(603)
                        if old != (207,142,109) or new[2] < max(new[0],new[1])+45:
                            raise RuntimeError(f"Picker drag did not change the selected color {old} -> {new}")
                        report["spectrum_drag"] = "".join(f"{v:02X}" for v in new)
                    type_text("bad-hex")
                    key(hwnd,0x0D)
                    frame("invalid")
                    with Image.open(out/"invalid.png") as image:
                        box = tuple(round(v*scale) for v in (548,570,738,608))
                        errors = image.crop(box).convert("RGB").getcolors(1000000)
                        if sum(n for n, (r,g,b) in errors if r > 140 and r > g+50 and r > b+50) < 60:
                            raise RuntimeError("An invalid hex entry did not show an error")
                    key(hwnd,0x1B)
                    frame("cancelled")
                    if stored():
                        raise RuntimeError("Invalid color was saved")
                    set_color("F219CC","custom")
                    count = pixels("custom","F219CC",preview)
                    if count < 45 or stored():
                        raise RuntimeError("Keyword preview did not stay in the draft")
                    report.update(preview_pixels=count, invalid=True)
                    select_page("console colors", True)
                    pick(336,146)
                    key(hwnd,0x23)
                    frame("bright-white")
                    key(hwnd,0x0D)
                    frame("keyboard-picker")
                    if pixels("keyboard-picker","FFFFFF",(554,534,627,563)) < 1000:
                        raise RuntimeError("End and Enter did not open Bright white")
                    key(hwnd,0x1B)
                    key(hwnd,0x24)
                    key(hwnd,0x28)
                    report["keyboard"] = True
                    set_color("223355","console")
                    if pixels("console","223355",preview) < 42000:
                        raise RuntimeError("Console preview did not update")
                    select_page("file status colors",True)
                    pick(334,221)
                    set_color("2BDFAB","vcs")
                    pick(834,669)
                    frame("saved")
                    if stored() != expected:
                        raise RuntimeError(f"Wrong saved palette {stored()}")
                    pick(754,669)
                    open_sample()
                    frame("editor")
                    keyword = pixels("editor","F219CC",editor)
                    untracked = pixels("editor","2BDFAB",(75,149,318,238))
                    if keyword < 80 or untracked < 45:
                        raise RuntimeError(f"Missing color in Project {keyword}, {untracked}")
                    report.update(apply=True, keyword_pixels=keyword, untracked_pixels=untracked, console=True)
                else:
                    if stored() != expected or pixels("defaults-1","F219CC",preview)<45:
                        raise RuntimeError("Settings failed to restore color overrides")
                    pick(329,146)
                    key(hwnd,0x2E)
                    frame("reset-one")
                    if pixels("reset-one","F219CC",preview) or stored()!=expected:
                        raise RuntimeError("Delete did not reset one draft attribute")
                    pick(754,669)
                    open_sample()
                    frame("restored")
                    if pixels("restored","F219CC",editor)<80 or stored()!=expected:
                        raise RuntimeError("Cancel did not restore the scheme")
                    click(hwnd,1275,22)
                    select_page("language defaults",False)
                    pick(437,103)
                    frame("scheme-choices")
                    key(hwnd,0x1B)
                    pick(820,103)
                    frame("reset-all")
                    pick(666,669)
                    frame("original")
                    if stored() or pixels("original","F219CC",editor):
                        raise RuntimeError("Restore defaults left custom colors")
                    report.update(restart=True, reset_one=True, cancel=True, reset_all=True)
                if sample.read_bytes()!=original:
                    raise RuntimeError("Color editing changed a file")
                report["file_unchanged"]=True
                continue

            if mode == "--layout":
                pick(21, 99)
                pick(21, 199)
                pick(58, 374)
                time.sleep(0.7)
                frame("settings")
                pick(26, 61)
                frame("recent")
                click(hwnd, 338, 207)
                frame("revisit")
                with Image.open(out / "revisit.png") as page:
                    if page.getpixel((round(478*scale), round(200*scale)))[:3] != (42, 67, 113):
                        raise RuntimeError("Settings history did not reopen Appearance")
                pick(754, 669)
                time.sleep(0.8)
                frame("commit")

                def divider(name, expected, vertical):
                    with Image.open(out / (name + ".png")) as shot:
                        def color(i, j):
                            a, b = (i, j) if vertical else (j, i)
                            return shot.getpixel((round(a*scale)+1, round(b*scale)+1))[:3]

                        offsets = (235, 310, 420) if vertical else (1190, 1260, 1320)
                        for point in range(expected-3, expected+4):
                            if all(color(point, j) != color(point-4, j) and color(point, j) != color(point+4, j)
                                   for j in offsets):
                                return point
                    raise RuntimeError(f"Missing divider near {expected} in {name}")

                x = divider("commit", 1113, True)
                y = divider("commit", 600, False)
                drag(hwnd, (x, 310), (x-48, 310))
                frame("details-wide")
                left = divider("details-wide", x-48, True)
                drag(hwnd, (left, 310), (left+48, 310))
                frame("details-restored")
                divider("details-restored", x, True)
                drag(hwnd, (1210, y), (1210, y-60))
                frame("summary-tall")
                top = divider("summary-tall", y-60, False)
                drag(hwnd, (1210, top), (1210, top+60))
                frame("summary-restored")
                divider("summary-restored", y, False)
                report.update(detail_drag=left-x, summary_drag=top-y, settings_history=True)
                for label, menu_y in [("bottom", 235), ("right", 259)]:
                    click(hwnd, 1061, 102)
                    frame("view-" + label)
                    click(hwnd, 942, menu_y)
                    time.sleep(0.5)
                    frame("preview-" + label)
                    current = settings()
                    if current.get("log_preview") != "true" or current.get("log_preview_right") != str(label == "right").lower():
                        raise RuntimeError(f"Log view menu did not switch to {label} preview")
                    report["preview_" + label] = True
                click(hwnd, 559, 102)
                frame("compact-filters")
                key(hwnd, 0x1B)
                click(hwnd, 641, 102)
                frame("compact-view")
                click(hwnd, 535, 223)
                time.sleep(0.5)
                frame("preview-restored")
                if settings().get("log_preview_right") != "false":
                    raise RuntimeError("The compact Log toolbar could not restore the bottom preview")
                report["compact_restore"] = True
                continue

            if mode == "--textmate":
                def count_syntax(name):
                    with Image.open(out/(name+".png")) as shot:
                        rect = tuple(round(v*scale) for v in (450, 114, 1030, 176))
                        colors = shot.crop(rect).convert("RGB").getcolors(500000)
                        return sum(n for n, color in colors if color in [(207,142,109),(106,171,115)])

                def add(folder, name):
                    pick(279, 160)
                    type_text(str(folder))
                    frame(name+"-input")
                    key(hwnd, 0x0D)
                    time.sleep(0.7)
                    frame(name)

                select_page("textmate bundles", False)
                frame(f"bundles-{iteration}")
                if not iteration:
                    add(blocked, "rejected")
                    with Image.open(out/"rejected.png") as shot:
                        rect = tuple(round(v*scale) for v in (476, 418, 980, 480))
                        colors = shot.crop(rect).convert("RGB").getcolors(1000000)
                        if sum(n for n,(r,g,b) in colors if r > 170 and r > g+60 and r > b+60) < 80:
                            raise RuntimeError("Missing the error for an invalid relative path")
                    report["outside_rejected"] = True
                    key(hwnd, 0x1B)
                    frame("after-rejection")
                    add(bundle, "installed")
                    add(bundle, "duplicate")
                    if settings().get("textmate_bundle") is not None:
                        raise RuntimeError("Saved a bundle before applying settings")
                    pick(277, 261)
                    frame("builtin-off")
                    pick(666, 669)
                    expected = f"true={bundle}"
                    if settings().get("textmate_bundle") != expected or settings().get("textmate_disabled") != "git":
                        raise RuntimeError(f"Bundle switches not saved: {settings().get('textmate_bundle')}, {settings().get('textmate_disabled')}")
                    click(hwnd, 20, 112)
                    click(hwnd, 140, 220, twice=True)
                    user.PostMessageW(hwnd, 0x200, 0, round(715*scale) | (round(463*scale) << 16))
                    time.sleep(0.8)
                    frame("highlight")
                    active = count_syntax("highlight")
                    if active < 100:
                        raise RuntimeError("The bundle did not color the editor")
                    type_text("greet")
                    key(hwnd, 0x09)
                    type_text("test")
                    frame("snippet")
                    if sample.read_bytes() != original:
                        raise RuntimeError("Expanding a snippet saved the file")
                    click(hwnd, 1375, 839)
                    time.sleep(0.8)
                    frame("saved")
                    if sample.read_bytes() != b"leaf hello(test)"+original:
                        raise RuntimeError(f"Unexpected snippet: {sample.read_bytes()!r}")
                    if sum(line.startswith("textmate_bundle=") for line in config.read_text(encoding="utf8").splitlines())!=1:
                        raise RuntimeError("Adding the same bundle registered a duplicate")
                    report.update(syntax_pixels=active, snippet=True, draft=True, builtin_switch=True, deduplicated=True)
                else:
                    if settings().get("textmate_bundle") != f"true={bundle}":
                        raise RuntimeError("Lost the enabled bundle on restart")
                    pick(754, 669)
                    click(hwnd, 140, 220, twice=True)
                    time.sleep(0.7)
                    frame("restart")
                    if count_syntax("restart") < 100:
                        raise RuntimeError("No highlights after restart")
                    click(hwnd, 1275, 22)
                    select_page("textmate bundles", False)
                    pick(280, 201)
                    frame("custom-off")
                    pick(666, 669)
                    time.sleep(0.8)
                    frame("disabled")
                    if settings().get("textmate_bundle") != f"false={bundle}" or count_syntax("disabled") != 0:
                        raise RuntimeError("Disabling the grammar left stale highlights")
                    click(hwnd, 1275, 22)
                    select_page("textmate bundles", False)
                    pick(847, 201)
                    frame("remove")
                    key(hwnd, 0x1B)
                    frame("cancel-remove")
                    if settings().get("textmate_bundle") != f"false={bundle}":
                        raise RuntimeError("Cancel did not preserve the registration")
                    pick(847, 201)
                    key(hwnd, 0x0D)
                    pick(666, 669)
                    if "textmate_bundle" in settings() or any(json.loads((bundle / name).read_bytes()) != value for name,value in data.items()):
                        raise RuntimeError("Removing a registration changed source files or left settings behind")
                    report.update(restart=True, disabled=True, cancel=True, removed=True, bundle_unchanged=True)
                continue

            if mode == "--languages":
                def mapping():
                    rows = [line.split("=", 2) for line in config.read_text(encoding="utf8").splitlines()
                            if line.startswith("template_language=")]
                    return {Path(row[2]): row[1] for row in rows}

                def choose(y, name, steps, from_end=False):
                    pick(824, y)
                    frame("choices-" + name)
                    for _ in range(steps+1):
                        key(hwnd, 0x26 if from_end else 0x28)
                    frame("selection-" + name)
                    key(hwnd, 0x0D)
                    frame(name)

                def syntax_colors(name):
                    with Image.open(out/(name+".png")) as shot:
                        rect = tuple(round(v*scale) for v in (450, 114, 1030, 168))
                        colors = shot.crop(rect).convert("RGB").getcolors(500000)
                        palette = Path(__file__).resolve().parents[2] / "app/assets/appearance.json"
                        scheme = json.loads(palette.read_bytes())["schemes"]["Islands Dark"]
                        syntax = {tuple(bytes.fromhex(scheme[key])) for key in
                                  ["DEFAULT_KEYWORD", "DEFAULT_STRING", "DEFAULT_FUNCTION_DECLARATION"]}
                        return sum(n for n, color in colors if color in syntax)

                select_page("template data languages", False)
                frame(f"languages-{iteration}")
                root_row = 168
                if not iteration:
                    pick(315, root_row+48)
                    frame("language-expanded")
                    pick(315, root_row+48)
                    choose(root_row+120, "rust", 6, True)
                    choose(root_row, "keep", 1)
                    key(hwnd, 0x0D)
                    frame("kept")
                    if mapping():
                        raise RuntimeError("Mappings reached disk before Apply")
                    pick(668, 669)
                    if mapping() != {repo:"plaintext", sample:"rust"}:
                        raise RuntimeError(f"Language selection was not saved: {mapping()}")
                    open_sample()
                    frame("rust-editor")
                    count = syntax_colors("rust-editor")
                    if count < 100:
                        raise RuntimeError(f"Expected Rust syntax in a txt file: {count}")
                    report.update(kept=True, rust_pixels=count)
                else:
                    if mapping() != {repo:"plaintext", sample:"rust"}:
                        raise RuntimeError("Mapping lost after restart")
                    choose(root_row, "discard", 1)
                    key(hwnd, 0x1B)
                    frame("language-cancelled")
                    pick(756, 669)
                    if mapping() != {repo:"plaintext", sample:"rust"}:
                        raise RuntimeError("Discarding a draft changed the saved rules")
                    open_sample()
                    frame("reopened-editor")
                    if syntax_colors("reopened-editor") < 100:
                        raise RuntimeError("Lost Rust syntax after restarting")
                    click(hwnd, 1265, 839)
                    time.sleep(0.65)
                    frame("status-language")
                    choose(root_row, "replace", 1)
                    click(hwnd, 836, 457)
                    frame("replaced")
                    pick(669, 669)
                    frame("plain-editor")
                    if mapping() != {repo:"plaintext"}:
                        raise RuntimeError(f"Nested overrides did not clear: {mapping()}")
                    count = syntax_colors("plain-editor")
                    if count > report["rust_pixels"] // 3:
                        raise RuntimeError(f"Editor syntax is stale: {count}")
                    report.update(replaced=True, cancel=True, restart=True, plain_pixels=count, status_link=True)
                if sample.read_bytes() != language_bytes:
                    raise RuntimeError("Assigning a language changed file contents")
                report["file_unchanged"] = True
                continue

            if mode == "--build":
                def tree_delta(a, b):
                    rect = tuple(round(n*scale) for n in (50, 95, 325, 365))
                    with Image.open(out/(a+".png")) as x, Image.open(out/(b+".png")) as y:
                        return sum(ImageChops.difference(x.crop(rect).convert("RGB"),
                                                         y.crop(rect).convert("RGB")).convert("L").histogram()[35:])

                def save_build_script(any_changes):
                    (repo/f"extra-save-{iteration}.txt").write_bytes(b"pending")
                    original = script.read_bytes()
                    click(hwnd, 133, 196, twice=True)
                    user.PostMessageW(hwnd, 0x200, 0, round(710*scale) | (round(461*scale) << 16))
                    time.sleep(0.8)
                    type_text("# rivet ")
                    frame(f"before-save-{iteration}")
                    if script.read_bytes() != original:
                        raise RuntimeError("Rivet saved without a request")
                    click(hwnd, 1375, 839)
                    time.sleep(3.6)
                    frame(f"after-save-{iteration}")
                    if script.read_bytes() != b"# rivet " + original:
                        raise RuntimeError("Save did not write the expected script")
                    delta = tree_delta(f"before-save-{iteration}", f"after-save-{iteration}")
                    if (any_changes and delta < 300) or (not any_changes and delta > 80):
                        raise RuntimeError(f"Unexpected project sync for a local save: {delta}")
                    report[f"save_{'any' if any_changes else 'external'}_delta"] = delta
                    report["local_edits"] = True

                def untracked(name):
                    rect = tuple(round(n*scale) for n in (106, 209, 207, 230))
                    with Image.open(out/(name+".png")) as image:
                        colors = image.crop(rect).convert("RGB").getcolors(500000)
                        return sum(n for n, (r, g, b) in colors if r > 180 and r > g + 60 and r > b + 60)

                select_page("build tools", False)
                frame(f"build-{iteration}")
                pick(753, 669)
                layout = config.with_suffix(".editor.dock.json")
                def project_open():
                    if not layout.exists():
                        return False
                    left = json.loads(layout.read_bytes())["left_dock"]
                    pane = left["panel"]
                    active = pane["info"]["tabs"]["active_index"]
                    return left["open"] and pane["children"][active]["panel_name"] == "RivetProject"
                if not project_open():
                    click(hwnd, 20, 112)
                time.sleep(1)
                frame(f"tree-{iteration}")
                if not project_open():
                    raise RuntimeError("Project tool window is not active")
                (repo/f"extra-{iteration}.txt").write_bytes(b"another file")
                time.sleep(2.5)
                frame(f"ordinary-{iteration}")
                if tree_delta(f"tree-{iteration}", f"ordinary-{iteration}") > 40:
                    raise RuntimeError("Unrelated changes refreshed the project")
                script.write_bytes(script.read_bytes() + b"# external change\n")
                time.sleep(3.2)
                frame(f"external-{iteration}")
                changed = tree_delta(f"ordinary-{iteration}", f"external-{iteration}")
                if (iteration and changed > 40) or (not iteration and changed < 300):
                    raise RuntimeError(f"Unexpected project refresh, pass {iteration}, delta {changed}")
                if not iteration:
                    if untracked("external-0") < 45:
                        raise RuntimeError("The new file did not have the untracked color")
                    report["untracked_color"] = True
                    save_build_script(False)
                click(hwnd, 1275, 22)
                select_page("build tools", False)
                frame(f"build-after-{iteration}")
                if not iteration:
                    pick(296, 126)
                    pick(267, 98)
                    pick(294, 153)
                    frame("off-all")
                    if settings().get("build_sync"):
                        raise RuntimeError("Stored the draft before accepting it")
                    pick(668, 669)
                    if settings().get("build_sync") != f"off_all={repo}":
                        raise RuntimeError(f"Expected disabled synchronization with Any selected: {settings().get('build_sync')}")
                    report.update(external_tree_delta=changed, unrelated_ignored=True, applied=True)
                else:
                    pick(302, 305)
                    time.sleep(0.7)
                    frame("manual")
                    pick(753, 669)
                    time.sleep(0.9)
                    frame("resynced")
                    manual = tree_delta("external-1", "resynced")
                    if manual < 300:
                        raise RuntimeError(f"Manual sync did not update the project: {manual}")
                    click(hwnd, 1275, 22)
                    select_page("build tools", False)
                    pick(267, 98)
                    pick(669, 669)
                    if settings().get("build_sync") != f"all={repo}":
                        raise RuntimeError("Restart did not preserve Any changes while disabled")
                    report.update(off_tree_delta=changed, restart=True, manual_tree_delta=manual)
                    save_build_script(True)
                continue

            if mode == "--integrations":
                original = config.read_bytes()
                select_page("plugins", False)
                frame(f"plugins-{iteration}")
                if not iteration:
                    pick(480, 271)
                    frame("hub-off")
                    pick(360, 136)
                    type_text("terminal")
                    frame("plugin-filter")
                    key(hwnd, 0x1B)
                    frame("plugin-clear")
                    def terminal_box(name):
                        with Image.open(out/(name+".png")) as shot:
                            box = tuple(round(v * scale) for v in (738, 455, 760, 484))
                            return shot.crop(box).convert("RGB").tobytes()
                    full = terminal_box("hub-off")
                    if full == terminal_box("plugin-filter") or full != terminal_box("plugin-clear"):
                        raise RuntimeError("The plugin filter did not narrow and restore the list")
                    report["clear_plugin_filter"] = True
                    pick(360, 136)
                    type_text("terminal")
                    pick(479, 213)
                    frame("terminal-off")
                select_page("required plugins", True)
                frame(f"required-{iteration}")
                if not iteration:
                    pick(821, 97)
                    frame("add-dependency")
                    key(hwnd, 0x28)
                    key(hwnd, 0x0D)
                    frame("required-added")
                else:
                    if settings().get("required_plugin") != f"Git4Idea={repo}":
                        raise RuntimeError("Lost the project-specific plugin requirement")
                    pick(832, 332)
                    pick(846, 168)
                    frame("required-restored")
                    pick(280, 436)
                    frame("plugins-via-link")
                    select_page("plugins", False)
                    frame("search-after-link")
                    pick(473, 391)
                    frame("terminal-restored")
                if config.read_bytes() != original:
                    raise RuntimeError("Plugin changes were saved before Apply")
                pick(669, 669)
                time.sleep(0.7)
                frame(f"workspace-plugins-{iteration}")
                current = settings()
                expected = dict(github_enabled="false", gitlab_enabled="true", terminal_enabled="false",
                                required_plugin=f"Git4Idea={repo}")
                if iteration:
                    expected.update(github_enabled="true", terminal_enabled="true", required_plugin=None)
                    with Image.open(out/"workspace-plugins-0.png") as off, Image.open(out/"workspace-plugins-1.png") as on:
                        box = tuple(round(v * scale) for v in (6, 754, 34, 784))
                        delta = ImageChops.difference(off.crop(box).convert("RGB"), on.crop(box).convert("RGB"))
                        if sum(delta.convert("L").histogram()[56:]) < 50:
                            raise RuntimeError("Terminal did not reappear on the tool stripe")
                    report.update(terminal_stripe_restored=True, enable_required=True, remove_local=True)
                diff = {k: current.get(k) for k, v in expected.items() if current.get(k) != v}
                if diff:
                    raise RuntimeError(f"Unexpected plugin settings on pass {iteration}: {diff}")
                if declaration.read_bytes() != original_xml:
                    raise RuntimeError("Project requirements changed")
                report.update(integrations=True, filtered=True, project_xml_unchanged=True,
                              required="Git4Idea", restart=bool(iteration))
                continue

            if mode == "--locations":
                original = config.read_bytes()
                pages = ["path variables", "trusted locations", "terminal"]
                for i, page in enumerate(pages):
                    select_page(page, i > 0)
                    frame(f"location-{i}-{iteration}")
                    if not iteration:
                        if i == 0:
                            pick(277, 123)
                            frame("path-new")
                            type_text("WORK")
                            click(hwnd, 689, 441)
                            type_text(str(root))
                            frame("path-values")
                            key(hwnd, 0x0D)
                            frame("path-ready")
                        elif i == 1:
                            pick(277, 123)
                            frame("trust-new")
                            type_text(str(repo))
                            key(hwnd, 0x0D)
                            frame("trust-ready")
                        else:
                            pick(410, 340)
                            type_text("$WORK$/project-sample/src")
                            frame("terminal-ready")
                if config.read_bytes() != original:
                    raise RuntimeError("A location changed settings before Apply")
                if iteration:
                    select_page("trusted locations", True)
                    pick(850, 151)
                    frame("trust-removed")
                    pick(753, 669)
                else:
                    pick(669, 669)
                time.sleep(0.6)
                expected = dict(path_variable=f"WORK={root}", trusted_location=str(repo),
                                terminal_directory="$WORK$/project-sample/src")
                current = settings()
                diff = {k: current.get(k) for k, v in expected.items() if current.get(k) != v}
                if diff:
                    raise RuntimeError(f"Unexpected location values on pass {iteration}: {diff}")
                if iteration:
                    if config.read_bytes() != original:
                        raise RuntimeError("Cancel changed the trusted list")
                    report.update(cancel=True, applied=True, restart=True, variable="WORK",
                                  start_directory=expected["terminal_directory"])
                continue

            if mode == "--shortcuts":
                select_page("presentation assistant", False)
                if not iteration:
                    pick(267, 94)
                frame(f"presentation-{iteration}")
                select_page("quick lists", True)
                frame(f"quick-edit-{iteration}")
                if not iteration:
                    pick(333, 119)
                    time.sleep(0.4)
                    type_text("My workflow")
                    pick(823, 220)
                    pick(849, 332)
                    pick(817, 179)
                    frame("quick-add")
                    pick(815, 209)
                    frame("quick-moved")
                    pick(849, 360)
                    pick(817, 179)
                    key(hwnd, 0x24)
                    key(hwnd, 0x28)
                    frame("quick-keyboard")
                    key(hwnd, 0x0D)
                    frame("quick-selected")
                pick(669, 669)
                time.sleep(0.6)
                current = settings()
                expected = dict(presentation="true", presentation_position="4", presentation_seconds="4",
                                quick_name="My workflow", quick_actions="commit,project,log,branches,settings,bookmarks")
                diff = {k: current.get(k) for k, v in expected.items() if current.get(k) != v}
                if diff:
                    raise RuntimeError(f"Shortcut preferences on pass {iteration}: {diff}")
                if not iteration:
                    continue
                frame("ready")
                click(hwnd, 59, 21)
                frame("hamburger")
                key(hwnd, 0x54)
                frame("tools")
                key(hwnd, 0x0D)
                frame("quick-list")
                key(hwnd, 0x28)
                key(hwnd, 0x0D)
                frame("action")
                time.sleep(4.3)
                frame("expired")
                box = tuple(round(v * scale) for v in (620, 754, 820, 804))
                with (Image.open(out / "quick-list.png") as base,
                      Image.open(out / "action.png") as action, Image.open(out / "expired.png") as expired):
                    def changed_pixels(image):
                        change = ImageChops.difference(base.crop(box), image.crop(box)).convert("L")
                        return sum(change.histogram()[30:])

                    if changed_pixels(action) < 300 * scale**2 or changed_pixels(expired) > 20 * scale**2:
                        raise RuntimeError("Expected a temporary action description at bottom center")
                report.update(restart=True, options=expected, keyboard_selection=True, popup_expired=True)
                continue

            if mode == "--assists":
                pages = ["live templates", "emmet", "inlay hints", "intentions"]
                expected = dict(live_files="*.rs", emmet_self_close="true", inlay_types="true",
                                intent_quote="false", live_body="TODO: $END$")
                for i, page in enumerate(pages):
                    select_page(page, i > 0)
                    if not iteration:
                        if i == 0:
                            pick(386, 284)
                            time.sleep(0.35)
                            type_text("*.rs")
                        else:
                            pick(268, (0, 204, 127, 155)[i])
                    frame(page.replace(" ", "-") + f"-{iteration}")
                pick(669, 669)
                time.sleep(0.6)
                current = settings()
                diff = {k: current.get(k) for k, v in expected.items() if current.get(k) != v}
                if diff:
                    raise RuntimeError(f"Editor actions lost settings on pass {iteration}: {diff}")
                if not iteration:
                    continue

                def new_file(name):
                    frame(name + "-project")
                    click(hwnd, 224, 62)
                    time.sleep(0.35)
                    click(hwnd, 257, 91)
                    time.sleep(0.55)
                    type_text(name)
                    frame(name + "-name")
                    key(hwnd, 0x0D)
                    for _ in range(50):
                        if (repo / name).is_file():
                            break
                        time.sleep(0.1)
                    time.sleep(0.8)
                    frame(name + "-editor")
                    if not (repo / name).is_file():
                        raise RuntimeError(f"Expected new project file {name}")

                def save(name, contents):
                    click(hwnd, 1375, 839)
                    time.sleep(0.7)
                    actual = (repo / name).read_text(encoding="utf-8")
                    if actual != contents:
                        frame("save-error")
                        raise RuntimeError(f"Unexpected text in {name}: {actual!a}")

                report.update(restart=True, options=expected)
                click(hwnd, 20, 112)
                time.sleep(0.7)
                new_file("index.html")
                type_text("ul>li.item$*2")
                frame("preview")
                key(hwnd, 0x09)
                frame("expanded")
                type_text("红")
                frame("typed")
                save("index.html", '<ul>\n    <li class="item1">红</li>\n    <li class="item2"></li>\n</ul>')
                report["emmet"] = True
                new_file("notes.rs")
                type_text("todo")
                frame("live")
                key(hwnd, 0x09)
                type_text("demo")
                frame("status")
                click(hwnd, 1231, 839)
                frame("actions")
                key(hwnd, 0x0D)
                frame("uppercase")
                save("notes.rs", "TODO: DEMO")
                report["uppercase"] = True
                click(hwnd, 59, 21)
                click(hwnd, 90, 137)
                frame("edit-menu")
                key(hwnd, 0x0D)
                frame("undo")
                save("notes.rs", "TODO: demo")
                report.update(live=True, undo=True)
                continue

            if mode == "--files":
                pages = ["file types", "scopes", "encodings", "file and code", "issue navigation"]
                expected = dict(ignored_names="*.dat;*.bak", search_scope="src/*;*.md",
                                new_utf8_bom="true", template_enabled="true", template_crlf="true",
                                issue_hash="false", issue_mr="false", issue_keys="false")
                for i, page in enumerate(pages):
                    select_page(page, i > 0)
                    if not iteration:
                        if i <= 1:
                            pick(386, 150)
                            time.sleep(0.25)
                            type_text(expected["ignored_names" if not i else "search_scope"])
                        elif i == 2:
                            pick(268, 152)
                        elif i == 3:
                            pick(268, 97)
                            pick(268, 259)
                        else:
                            for y in (125, 155, 185):
                                pick(268, y)
                    frame(page.replace(" ", "-") + f"-{iteration}")
                pick(669, 669)
                time.sleep(0.7)
                current = settings()
                diff = {k: current.get(k) for k, v in expected.items() if current.get(k) != v}
                if diff:
                    raise RuntimeError(f"File options did not round-trip on pass {iteration}: {diff}")
                if iteration:
                    report.update(restart=True, options=expected)
                    click(hwnd, 20, 112)
                    time.sleep(0.7)
                    frame("project")
                    click(hwnd, 224, 62)
                    time.sleep(0.4)
                    click(hwnd, 257, 91)
                    time.sleep(0.55)
                    type_text("Example.md")
                    frame("name")
                    key(hwnd, 0x0D)
                    time.sleep(0.8)
                    frame("created")
                    example = repo / "Example.md"
                    if example.read_bytes() != b"\xef\xbb\xbf# Example\r\n":
                        raise RuntimeError("Incorrect new file encoding, template or line endings")
                    report["utf8_bom_and_crlf"] = True
                continue

            if mode == "--workspace":
                pages = {
                    "terminal": [125, 241, 271],
                    "notifications": [96, 126],
                    "confirmation": [125, 155],
                    "shelf": [191, 221],
                    "github": [283],
                    "gitlab": [],
                }
                expected = {
                    "terminal_powershell": "true", "terminal_scroll_on_input": "false",
                    "terminal_block_cursor": "true", "notification_badge": "false",
                    "notify_vcs_status": "false", "confirm_stash_drop": "false",
                    "confirm_shelf_delete": "false", "shelf_keep_changes": "true",
                    "shelf_stage": "false", "github_diff": "true",
                    "github_state": "open", "gitlab_state": "closed",
                }
                snapshot = settings()
                for i, (page, rows) in enumerate(pages.items()):
                    select_page(page, i > 0)
                    if not iteration:
                        for y in rows:
                            pick(268, y)
                        if page in ("github", "gitlab"):
                            pick(478, 215)
                            frame(page + "-menu")
                            pick(474, 264 if page == "github" else 285)
                    frame(f"{page}-{iteration}")
                if not iteration:
                    if settings() != snapshot:
                        raise RuntimeError("Draft controls wrote before Apply")
                    pick(834, 669)
                    time.sleep(0.5)
                current = settings()
                diff = {k: current.get(k) for k, v in expected.items() if current.get(k) != v}
                if diff:
                    raise RuntimeError(f"Settings did not round-trip on pass {iteration}: {diff}")
                if iteration:
                    report["restart"] = True
                    report["options"] = expected
                else:
                    report["apply"] = True
                    select_page("notifications", True)
                    pick(268, 96)
                    pick(755, 669)
                    if settings() != current:
                        raise RuntimeError("Cancel changed applied options")
                    report["cancel"] = True
                continue

            if signed or mode == "--log":
                def changed(a, b, region):
                    box = tuple(round(coord * scale) for coord in region)
                    with Image.open(out / (a + ".png")) as first, Image.open(out / (b + ".png")) as last:
                        delta = ImageChops.difference(first.crop(box).convert("RGB"), last.crop(box).convert("RGB"))
                        return sum(delta.convert("L").histogram()[12:])

                time.sleep(3)
                pick(78, 64)
                time.sleep(0.6)
                type_text("columns")
                frame(f"log-{iteration}")
                if not iteration:
                    for y in (200, 229, 258, 287, 316, 380):
                        pick(300, y)
                    if signed:
                        pick(320, 574)
                        pick(648, 349)
                        key(hwnd, 0x26)
                else:
                    pick(470, 410)
                frame(f"draft-{iteration}")
                pick(669, 669)
                time.sleep(0.6)
                frame(f"layout-{iteration}")
                expected = dict(log_first_ref="false", log_tag_names="true", log_committer_time="true",
                                log_refs_left="true", log_merge_parents="true", log_preview="true",
                                log_preview_right="true" if iteration else "false")
                if signed:
                    expected.update(log_signature="true", log_issue_hover="true", log_issue_delay="750")
                if not all(settings().get(k) == v for k, v in expected.items()):
                    raise RuntimeError("Log preferences did not survive Apply or restart")
                click(hwnd, 530, 134)
                time.sleep(2.5)
                frame(f"selection-{iteration}")
                if not iteration:
                    if signed:
                        def hover(x, y):
                            user.PostMessageW(hwnd, 0x200, 0, round(x * scale) | (round(y * scale) << 16))
                            time.sleep(1.7)

                        with Image.open(out / "selection-0.png") as img:
                            def verified(y):
                                box = tuple(round(v * scale) for v in (1066, y-9, 1089, y+9))
                                colors = img.crop(box).convert("RGB").getcolors(maxcolors=4096)
                                return sum(n for n, (r, g, b) in colors if g > r + 32 and g > b + 24) > 40
                            if [verified(y) for y in (134, 160, 186, 212)] != [False, False, True, False]:
                                raise RuntimeError("Signed and unsigned row icons do not match Git")
                        hover(496, 184)
                        frame("issue")
                        hover(805, 380)
                        frame("dismiss")
                        box = (510, 210, 824, 290)
                        if changed("selection-0", "issue", box) < 1200 or changed("selection-0", "dismiss", box) > 150:
                            raise RuntimeError("Issue preview did not appear and dismiss over the third row")
                        report.update(verified=True, issue_hover=True)
                    click(hwnd, 1250, 134)
                    frame("parents")
                    click(hwnd, 1170, 181)
                    time.sleep(2.5)
                    frame("other-parent")
                    drag(hwnd, (712, 578), (712, 520))
                    frame("resized-bottom")
                    if changed("selection-0", "other-parent", (410, 645, 760, 676)) < 120:
                        raise RuntimeError("Switching parent did not update the diff header")
                    if changed("selection-0", "other-parent", (1160, 171, 1350, 192)) < 80:
                        raise RuntimeError("Switching parent did not update the changed file")
                    if changed("other-parent", "resized-bottom", (412, 530, 670, 570)) < 200:
                        raise RuntimeError("Bottom preview did not resize")
                else:
                    drag(hwnd, (977, 281), (918, 281))
                    frame("resized-right")
                    if changed("selection-1", "resized-right", (920, 90, 1310, 190)) < 500:
                        raise RuntimeError("Right preview did not resize")
                report[f"layout{iteration}"] = expected
                continue

            if mode == "--menus":
                if iteration:
                    frame("restart")
                    pick(669, 669)
                    frame("separate")
                    click(hwnd, 86, 21)
                    frame("view-separate")
                    key(hwnd, 0x23)
                    key(hwnd, 0x26)
                    key(hwnd, 0x0D)
                    frame("dismissed")
                    if settings().get("show_status_bar") != "false":
                        raise RuntimeError("Separate menu did not toggle the status bar")
                    box = tuple(round(v * scale) for v in (81, 53, 303, 200))
                    with (Image.open(out / "separate.png") as base,
                          Image.open(out / "view-separate.png") as opened,
                          Image.open(out / "dismissed.png") as closed):
                        def diff(img):
                            change = ImageChops.difference(base.crop(box), img.crop(box)).convert("L")
                            return sum(change.histogram()[10:])
                        if diff(opened) < 900 * scale or diff(closed) > diff(opened) / 4:
                            raise RuntimeError("Single-click menu stayed open after a toggle")
                    layout = config.with_suffix(".editor.dock.json")
                    drag(hwnd, (403, 281), (463, 281))
                    frame("resized")
                    before_drag = json.loads(layout.read_bytes())
                    if before_drag["left_dock"]["size"] < 395:
                        raise RuntimeError("Alt-only dragging disabled resizing")
                    drag(hwnd, (81, 102), (680, 344))
                    frame("drag-blocked")
                    after_drag = json.loads(layout.read_bytes())
                    if before_drag != after_drag:
                        raise RuntimeError("Drag without Alt changed the dock")
                    report.update(menus=True, restart=True, drag_blocked=True, resized=True)
                    continue
                pick(754, 669)
                click(hwnd, 59, 21)
                frame("hamburger")
                key(hwnd, 0x1B)
                click(hwnd, 1275, 22)
                pick(465, 519)
                frame("placements")
                pick(423, 568)
                frame("merged-preview")
                pick(669, 669)
                frame("merged")
                if settings().get("main_menu") != "MERGED_WITH_MAIN_TOOLBAR":
                    raise RuntimeError("Wrong merged menu mode")
                click(hwnd, 131, 22)
                frame("view")
                key(hwnd, 0x23)
                key(hwnd, 0x26)
                frame("selected")
                key(hwnd, 0x0D)
                frame("hidden")
                if settings().get("show_status_bar") != "false":
                    raise RuntimeError("Keyboard did not toggle the status bar")
                key(hwnd, 0x0D)
                frame("restored")
                if settings().get("show_status_bar") != "true":
                    raise RuntimeError("Menu did not stay open for the second toggle")
                key(hwnd, 0x1B)
                click(hwnd, 1275, 22)
                pick(293, 476)
                for y in (328, 386, 415, 444):
                    pick(607, y)
                frame("menu-options")
                pick(465, 519)
                pick(423, 588)
                pick(669, 669)
                frame("separate-preview")
                saved = settings()
                if saved.get("main_menu") != "SEPARATE_TOOLBAR" or saved.get("alt_drag") != "true":
                    raise RuntimeError("Separate menu mode or drag limit was lost")
                for k in ("menu_mnemonics", "control_mnemonics", "menu_icons", "keep_popups"):
                    if saved.get(k) != "false":
                        raise RuntimeError(f"Did not save {k}")
                continue
            if mode in rebase_modes:
                rebase.exercise(out, hwnd, scale, frame, state, report, iteration)
                continue
            if repositories:
                roots.exercise(out, hwnd, scale, frame, report, repo if mode == "--repository-refs" else None)
                continue

            if mode == "--commit-dialog":
                from probe_commit_dialog import exercise_commit
                exercise_commit(repo, env, out, hwnd, scale, iteration, frame, type_text, settings, state, report)
                continue

            if mode == "--git-files":
                from probe_git_files import exercise_files
                exercise_files(repo, env, out, hwnd, scale, frame, state, report)
                continue

            if mode == "--rollback":
                def review(name):
                    click(hwnd, 86, 102)
                    for _ in range(15):
                        time.sleep(0.45)
                        frame(name)
                        with Image.open(out / (name + ".png")) as shot:
                            ys = [y for y in range(590, 760)
                                  if shot.getpixel((round(930 * scale), round(y * scale)))[:3] == (56, 113, 225)]
                            if len(ys) > 10:
                                return ys[0] + 7
                    raise RuntimeError("Missing rollback confirmation")

                def confirm(y, expected, name):
                    click(hwnd, 930, y)
                    for _ in range(25):
                        if source.read_bytes() == expected:
                            break
                        time.sleep(0.25)
                    time.sleep(0.9)
                    frame(name)
                    if source.read_bytes() != expected or before[:2] != state()[:2]:
                        raise RuntimeError(f"Wrong file, HEAD or index after {name}")

                review("review")
                key(hwnd, 0x1B)
                if state() != before:
                    raise RuntimeError("Cancel modified files or the index")
                y = review("select")
                key(hwnd, 0x20)
                frame("partial")
                confirm(y, kept, "kept")
                y = review("remaining")
                confirm(y, staged, "restored")
                report.update(cancel_preserved_files=True, preserved_unchecked_line=True, restored_from_index=True)
                continue

            if mode == "--reset":
                def open_reset(y, name):
                    point = round(552 * scale) | (round(y * scale) << 16)
                    for message, pressed in ((0x200, 0), (0x204, 2), (0x205, 0)):
                        user.PostMessageW(hwnd, message, pressed, point)
                    time.sleep(0.85)
                    frame(name + "-menu")
                    click(hwnd, 635, y + 153)
                    time.sleep(1.25)
                    frame(name)

                def selected_option(name, position):
                    with Image.open(out / (name + ".png")) as shot:
                        active = [i for i in range(4)
                                  if shot.getpixel((round(456 * scale), round((383 + 51 * i) * scale)))[:3] == (56, 113, 225)]
                        if active != [position]:
                            raise RuntimeError(f"Unexpected Reset mode in {name}: {active}")

                if not iteration:
                    open_reset(157, "mixed")
                    selected_option("mixed", 1)
                    key(hwnd, 0x28)
                    key(hwnd, 0x0D)
                    frame("hard-blocked")
                    if state() != before:
                        raise RuntimeError("Hard reset ran without the discard confirmation")
                    key(hwnd, 0x1B)
                    frame("cancelled")
                    if state() != before or "reset_mode" in settings():
                        raise RuntimeError("Cancel changed the repository or saved a mode")
                    open_reset(157, "second")
                    key(hwnd, 0x26)
                    frame("soft")
                    selected_option("soft", 0)
                    key(hwnd, 0x0D)
                    for _ in range(40):
                        if settings().get("reset_mode", "").startswith("soft="):
                            break
                        time.sleep(0.25)
                    frame("after")
                    if reset_git("rev-parse", "HEAD").decode().strip() != head or reset_git("rev-parse", "ORIG_HEAD").decode().strip() != tip:
                        raise RuntimeError("Reset did not move to the selected commit")
                    if not settings().get("reset_mode", "").startswith("soft="):
                        raise RuntimeError("Soft mode was not saved")
                    post_reset = state()
                else:
                    open_reset(131, "restored")
                    selected_option("restored", 0)
                    key(hwnd, 0x1B)
                    if state() != post_reset:
                        raise RuntimeError("Reopening the dialog modified the repository")
                    open_reset(131, "before-edit")
                    click(hwnd, 491, 485)
                    click(hwnd, 461, 571)
                    frame("hard-confirmed")
                    readme = repo / "README.md"
                    readme.write_bytes(b"External edit after preview\n")
                    stale = state()
                    key(hwnd, 0x0D)
                    for _ in range(15):
                        time.sleep(0.5)
                        frame("stale")
                        with Image.open(out / "stale.png") as shot:
                            message = shot.crop(tuple(round(v * scale) for v in (455, 378, 990, 464))).convert("RGB")
                            if sum(n for n, (r, g, b) in message.getcolors(65536) if r > 175 and g < 118 and b < 118) > 80:
                                break
                    else:
                        raise RuntimeError("No rejection was shown for an edit after review")
                    if stale != state() or readme.read_bytes() != b"External edit after preview\n":
                        raise RuntimeError("Reset overwrote a late edit")
                    key(hwnd, 0x1B)
                    readme.write_bytes(saved_files["README.md"])
                    if state() != post_reset or not settings().get("reset_mode", "").startswith("soft="):
                        raise RuntimeError("Stale reset modified the repository or remembered Hard")
                continue

            if mode == "--patch":
                patch = root / "review.patch"
                source = repo / "src/main.rs"
                changed = source.read_bytes()

                def git_bytes(*args):
                    return subprocess.check_output(["git", *args], cwd=repo, env=env)

                def preview(name):
                    type_text("../review.patch")
                    key(hwnd, 0x0D)
                    time.sleep(0.7)
                    frame(name)

                def apply_preview(name):
                    click(hwnd, 165, 102)
                    frame(name + "-menu")
                    click(hwnd, 225, 239)
                    frame(name + "-path")
                    preview(name)

                point = round(157 * scale) | (round(159 * scale) << 16)
                for message, pressed in ((0x200, 0), (0x204, 2), (0x205, 0)):
                    user.PostMessageW(hwnd, message, pressed, point)
                time.sleep(0.65)
                frame("create-menu")
                click(hwnd, 228, 310)
                frame("create-path")
                preview("create")
                if patch.exists() or state() != before:
                    raise RuntimeError("Preview wrote files")
                click(hwnd, 861, 645)
                frame("back")
                key(hwnd, 0x0D)
                time.sleep(0.7)
                frame("created-again")
                if patch.exists() or state() != before:
                    raise RuntimeError("Back and preview wrote files")
                click(hwnd, 940, 645)
                frame("exported")
                expected = git_bytes("diff", "--binary", "--full-index", "HEAD", "--", "src/main.rs")
                if not patch.exists() or patch.read_bytes() != expected or state() != before:
                    raise RuntimeError("Export did not match Git")
                source.write_bytes(git_bytes("show", "HEAD:src/main.rs"))
                click(hwnd, 60, 102)
                clean = state()
                apply_preview("cancel")
                key(hwnd, 0x1B)
                frame("cancelled")
                if state() != clean:
                    raise RuntimeError("Cancel modified the repository")
                apply_preview("stale")
                patch.write_bytes(expected.replace(b"Line 17 ", b"Edited 17 "))
                click(hwnd, 940, 645)
                time.sleep(0.7)
                frame("stale-error")
                if state() != clean:
                    raise RuntimeError("A changed patch applied without a new review")
                patch.write_bytes(expected)
                key(hwnd, 0x1B)
                apply_preview("apply")
                if state() != clean:
                    raise RuntimeError("Apply preview modified the repository")
                click(hwnd, 940, 645)
                time.sleep(0.8)
                frame("applied")
                if source.read_bytes() != changed or patch.read_bytes() != expected or state() != before:
                    raise RuntimeError("Round trip changed files or index")
                if (repo / "binary.dat").read_bytes() != b"\0abcd" or (repo / "src/local.txt").read_bytes() != b"untracked\n":
                    raise RuntimeError("Round trip changed an untracked file")
                report.update(export_matches_git=True, patch_bytes=len(expected), cancel_preserved_files=True,
                              back_preserved_path=True, stale_patch_rejected=True, untracked_unchanged=True,
                              preview_read_only=True, round_trip=True, index_unchanged=True)
                continue

            if mode == "--changelists":
                def menu(y, name):
                    point = round(157 * scale) | (round(y * scale) << 16)
                    for message, pressed in ((0x200, 0), (0x204, 2), (0x205, 0)):
                        user.PostMessageW(hwnd, message, pressed, point)
                    time.sleep(0.65)
                    frame(name)

                def move_menu(y, name):
                    menu(y, name + "-menu")
                    user.PostMessageW(hwnd, 0x200, 0, round(225 * scale) | (round((y + 70) * scale) << 16))
                    time.sleep(0.8)
                    frame(name + "-targets")
                    click(hwnd, 407, y + 72)

                def verify(name, names, active, paths):
                    frame(name)
                    files = list(root.glob("settings.changelists-*.json"))
                    if len(files) != 1 or json.loads(files[0].read_bytes()) != [names, active, paths]:
                        raise RuntimeError(f"Unexpected list assignments in {name}")
                    if before != state():
                        raise RuntimeError(f"Git state changed in {name}")
                    report[name] = dict(names=names, active=active, paths=paths)
                    if name in ("created", "returned"):
                        with Image.open(out / (name + ".png")) as shot:
                            selected = [y for y in (135, 159, 183, 207)
                                        if shot.getpixel((round(295 * scale), round(y * scale)))[:3] == (42, 67, 113)]
                        if selected != ([183] if name == "created" else [159]):
                            raise RuntimeError(f"Selection did not follow the moved file in {name}: {selected}")
                        report[name]["selected_file"] = "src/main.rs"

                pick(754, 669)
                assigned = {"src/main.rs": 2}
                if not iteration:
                    move_menu(159, "new")
                    frame("prompt")
                    type_text("Backend")
                    key(hwnd, 0x0D)
                    verify("created", ["Backend"], 0, assigned)
                    menu(159, "group-menu")
                    click(hwnd, 225, 277)
                    frame("rename")
                    type_text("Changes")
                    key(hwnd, 0x0D)
                    verify("duplicate", ["Backend"], 0, assigned)
                    type_text("Fixes")
                    key(hwnd, 0x0D)
                    verify("renamed", ["Fixes"], 0, assigned)
                    menu(159, "activate-menu")
                    click(hwnd, 225, 253)
                    verify("active", ["Fixes"], 2, assigned)
                else:
                    verify("reopened", ["Fixes"], 2, assigned)
                    move_menu(183, "return")
                    verify("returned", ["Fixes"], 2, {"src/main.rs": 0})
                    menu(183, "remove-menu")
                    click(hwnd, 225, 301)
                    frame("confirm")
                    key(hwnd, 0x1B)
                    verify("cancelled", ["Fixes"], 2, {"src/main.rs": 0})
                    menu(183, "retry-menu")
                    click(hwnd, 225, 301)
                    key(hwnd, 0x0D)
                    verify("removed", [], 0, {})
                continue

            if mode == "--panes":
                from probe_workspace import restore_panes
                restore_panes(hwnd, frame, out, config, report, placement, iteration >= 3)
                continue

            if mode == "--vision":
                def colors(name, area):
                    frame(name)
                    with Image.open(out / (name + ".png")) as image:
                        rect = tuple(round(v * scale) for v in area)
                        pixels = image.crop(rect).convert("RGB").getcolors(2000000)
                        return {bytes(rgb).hex(): n for n, rgb in pixels}

                def preview(name, adapted):
                    counts = colors(name, (530, 239, 1142, 535))
                    keys = ("29452e", "453900", "62d8ca", "ffca60") if adapted else (
                        "294436", "45302b", "73bd79")
                    report[name] = {k: counts.get(k, 0) for k in keys}
                    if any(counts.get(k, 0) < 10 * scale ** 2 for k in keys):
                        raise RuntimeError(f"Unexpected vision preview in {name}: {report[name]}")
                    thumb = "40434a" if name in ("default", "reverted") else "d1d3d9"
                    with Image.open(out / (name + ".png")) as image:
                        rect = tuple(round(v * scale) for v in (1132, 338, 1147, 432))
                        track = image.crop(rect).convert("RGB").getcolors(65536)
                        pixels = sum(n for n, rgb in track if bytes(rgb).hex() == thumb)
                        if pixels < 100 * scale ** 2:
                            raise RuntimeError(f"Missing {thumb} scrollbar inside {name}")
                        report[name]["scrollbar"] = thumb

                select_page("contrast scrollbars", False)
                if not iteration:
                    preview("default", False)
                    pick(268, 125)
                    preview("contrast", False)
                    pick(268, 157)
                    preview("adapted", True)
                    if settings().get("red_green_support") == "true" or settings().get("contrast_scrollbars") == "true":
                        raise RuntimeError("Vision preview saved before Apply")
                    pick(831, 669)
                    frame("applied")
                    pick(268, 125)
                    pick(268, 157)
                    preview("reverted", False)
                else:
                    preview("restart", True)
                    drag(hwnd, (1140, 372), (1140, 422))
                    scrolled = colors("dragged", (537, 336, 1128, 434))
                    if scrolled.get("29452e", 0) > 100 or scrolled.get("d4a6ff", 0) < 20:
                        raise RuntimeError("Dragging did not reveal the last status")
                    report["dragged_to_unversioned"] = True
                pick(754, 669)
                for flag in ("contrast_scrollbars", "red_green_support"):
                    if settings().get(flag) != "true":
                        raise RuntimeError(f"Expected {flag} after Cancel")
                click(hwnd, 154, 158, twice=True)
                time.sleep(0.8)
                counts = colors(f"diff-{iteration}", (435, 186, 1390, 734))
                report[f"added_pixels_{iteration}"] = counts.get("29452e", 0)
                if counts.get("29452e", 0) < 4000 or counts.get("294436", 0) > 100:
                    raise RuntimeError("Work tree diff did not use the adjusted added color")
                continue

            if mode == "--inspections":
                def choose(x, y, position, name):
                    pick(x, y)
                    frame(name)
                    for _ in range(position):
                        key(hwnd, 0x28)
                    key(hwnd, 0x0D)

                expected = dict(check_blank="true", check_subject="true", check_body="true",
                                blank_severity="error", subject_severity="weak_warning",
                                body_severity="warning", subject_limit="40", body_limit="72")
                if not iteration:
                    select_page("inspection severity", False)
                    frame("inspections")
                    pick(268, 96)
                    frame("all-on")
                    choose(707, 132, 1, "blank-level")
                    pick(347, 178)
                    frame("subject")
                    choose(707, 132, 3, "subject-level")
                    choose(695, 168, 1, "subject-limit")
                    frame("subject-draft")
                    if settings().get("check_blank") == "true":
                        raise RuntimeError("Inspection options applied before Apply")
                    pick(831, 669)
                    frame("applied")
                    pick(268, 96)
                    frame("all-off")
                    pick(754, 669)
                else:
                    select_page("commit", False)
                    frame("commit-settings")
                    pick(370, 236)
                    frame("commit-subject")
                    pick(754, 669)
                saved = settings()
                for name, value in expected.items():
                    if saved.get(name) != value:
                        raise RuntimeError(f"Expected {name}={value}, got {saved.get(name)}")
                if not iteration:
                    click(hwnd, 119, 603)
                    type_text("A long subject that exceeds the configured forty characters")
                    frame("weak-subject")
                    key(hwnd, 0x0D)
                    type_text("body")
                    frame("error-blank")
                    click(hwnd, 99, 773)
                    frame("notice-settings")
                    pick(268, 130)
                    pick(667, 669)
                    frame("fallback")
                    if settings().get("check_blank") != "false":
                        raise RuntimeError("Could not disable the blank line rule")
                    click(hwnd, 99, 773)
                    frame("subject-settings")
                    pick(268, 130)
                    pick(667, 669)
                    frame("restored")
                else:
                    check_inspection_frames(out, scale)
                    report.update(notices=["weak_warning", "error", "weak_warning", "error"],
                                  linked_rules=["blank", "subject"], shared_subject_options=True)
                report.update(inspections=expected, cancel=True, restart=bool(iteration))
                continue

            if mode == "--editor":
                previous = settings()
                frame(f"appearance-{iteration}")
                if not iteration:
                    select_page("ligatures", False)
                    frame("font")
                    pick(262, 179)
                    pick(262, 214)
                    frame("font-checked")
                    pick(511, 100)
                    frame("fonts")
                    key(hwnd, 0x1B)
                    pick(834, 669)
                    frame("font-applied")
                    selected = settings()
                    if selected.get("monospaced") != "true" or selected.get("ligatures") != "true":
                        raise RuntimeError("Font preferences did not apply")
                    pick(219, 64)
                    select_page("soft wrap", False)
                    frame("general")
                    pick(268, 125)
                    pick(268, 155)
                    frame("general-checked")
                    pick(219, 64)
                    select_page("tab size", False)
                    frame("style")
                    pick(268, 125)
                    pick(349, 155)
                    frame("tab-sizes")
                    for _ in range(2):
                        key(hwnd, 0x28)
                    key(hwnd, 0x0D)
                    frame("style-tabs")
                    pick(219, 64)
                    select_page("paired brackets", False)
                    frame("editing")
                    if settings().get("hard_tabs") == "true":
                        raise RuntimeError("Code Style saved before Apply")
                    pick(831, 669)
                    previous = settings()
                    pick(268, 125)
                    pick(754, 669)
                else:
                    select_page("font", False)
                    frame("font-restart")
                    pick(219, 64)
                    select_page("smart indent", False)
                    frame("editing-restart")
                    pick(268, 125)
                    pick(268, 155)
                    frame("editing-off")
                    pick(667, 669)
                expected = dict(ligatures="true", monospaced="true", hard_tabs="true", soft_wrap="true",
                                indent_guides="false", tab_size="2", auto_close_pairs="true", smart_indent="true")
                for name, value in expected.items():
                    if previous.get(name) != value:
                        raise RuntimeError(f"Expected {name}={value}, got {previous.get(name)}")
                if iteration:
                    expected.update(auto_close_pairs="false", smart_indent="false")
                if any(settings().get(k) != v for k, v in expected.items()):
                    raise RuntimeError("Editor settings did not respect Cancel or OK")
                open_sample(244 if iteration else 220)
                frame(f"source-{iteration}")
                type_text("{")
                key(hwnd, 0x0D)
                type_text('"v')
                frame(f"typed-{iteration}")
                click(hwnd, 1375, 839)
                time.sleep(0.7)
                frame(f"saved-{iteration}")
                path = repo / ("second.rs" if iteration else "sample.rs")
                data = path.read_bytes()
                if data != (b'{\n"v\n' if iteration else b'{\n\t"v"\n}\n'):
                    raise RuntimeError(f"Unexpected saved editor text {data!r}")
                report[path.name] = data.decode()
                report.update(font=True, formatting=True, restart=bool(iteration), cancel=True)
                continue

            if iteration:
                if frame("restart") != (247, 248, 249):
                    raise RuntimeError("Appearance did not survive restart")
                pick(750, 669)
                click(hwnd, 375, 801)
                frame("commit")
                pick(242, 94)
                pick(669, 669)
                if settings()["clear_initial"] != "false":
                    raise RuntimeError("Commit preference was not saved by OK")
                report["restart"] = True
                continue

            frame("appearance")
            snapshot = settings()
            pick(294, 325)
            pick(754, 669)
            frame("cancel")
            if settings() != snapshot:
                raise RuntimeError("Cancel wrote to disk")
            click(hwnd, 1275, 22)
            pick(465, 99)
            frame("themes")
            pick(387, 155)
            if frame("preview") != (247, 248, 249):
                raise RuntimeError("Selecting Islands Light did not change the preview")
            if settings() != snapshot:
                raise RuntimeError("Preview wrote to disk")
            pick(293, 325)
            pick(834, 669)
            frame("applied")
            if settings()["theme_id"] != "Islands Light" or settings()["compact"] != "true":
                raise RuntimeError("Apply did not persist the draft")
            pick(298, 325)
            pick(755, 669)
            if settings()["compact"] != "true":
                raise RuntimeError("Cancel discarded applied preferences")
            click(hwnd, 1275, 22)
            pick(78, 64)
            type_text("color scheme")
            frame("color-scheme")
            key(hwnd, 0x1B)
            frame("cleared")
            key(hwnd, 0x1B)
            frame("closed")
            report.update(cancel=True, preview=True, apply=True)
        finally:
            if hwnd and window_for(process.pid) == hwnd:
                user.PostMessageW(hwnd, 0x10, 0, 0)
            try:
                process.wait(timeout=15)
            except subprocess.TimeoutExpired:
                process.terminate()
                process.wait()
                raise
        if process.returncode:
            raise RuntimeError("Test window exited with an error")
    if mode == "--locations":
        output = root / "working-dir.txt"
        env.pop("REBASED_START", None)
        env["REBASED_TERMINAL_COMMAND"] = f'cd > "{output}"'
        process = subprocess.Popen([exe, repo], env=env)
        try:
            for _ in range(300):
                if output.is_file() and output.stat().st_size:
                    break
                if process.poll() is not None:
                    break
                time.sleep(0.1)
            if not output.exists() or Path(output.read_text().strip()) != repo / "src":
                raise RuntimeError("Terminal did not resolve the named location")
            report["terminal_cwd"] = "project-sample/src"
        finally:
            hwnd = window_for(process.pid)
            if hwnd:
                user.PostMessageW(hwnd, 0x10, 0, 0)
            try:
                process.wait(timeout=15)
            except subprocess.TimeoutExpired:
                process.terminate()
                process.wait()
                raise
        if process.returncode:
            raise RuntimeError("Terminal window exited with an error")
    after = state()
    if mode in rebase_modes:
        rebase.verify(report)
    elif mode == "--commit-dialog":
        if before[0] == after[0] or before[1] == after[1]:
            raise RuntimeError("The commit did not advance HEAD and update the index")
        report.update(committed=True)
    elif mode == "--git-files":
        if before[0] != after[0] or before[3] != after[3]:
            raise RuntimeError("File actions changed HEAD or the unrelated unstaged diff")
        report.update(head_unchanged=True, unrelated_diff_unchanged=True)
    elif mode == "--rollback":
        if before[:2] != after[:2] or source.read_bytes() != staged or subprocess.check_output(["git", "diff"], cwd=repo, env=env):
            raise RuntimeError("Rollback left unstaged changes or changed HEAD or the index")
        if (repo / "binary.dat").read_bytes() != b"\0abcd" or (repo / "src/local.txt").read_bytes() != b"untracked\n":
            raise RuntimeError("Rollback modified an untracked file")
        report.update(head_and_index_unchanged=True, untracked_unchanged=True)
    elif mode == "--reset":
        if after[1] != before[1] or after[3] != before[3] or any((repo / p).read_bytes() != contents for p, contents in saved_files.items()):
            raise RuntimeError("Soft reset modified the index or worktree")
        if reset_git("diff", "--cached", "--name-only").splitlines() != [b"README.md", b"docs/notes.md"]:
            raise RuntimeError("Unexpected staged paths after soft reset")
        report.update(original_head=tip, target=head, mode="soft", orig_head_verified=True, index_unchanged=True,
                      files_unchanged=True, cancelled=True, hard_confirmation_required=True, reopened=True,
                      restored_mode="soft", late_edit_preserved=True)
    elif mode == "--git-recovery":
        recovery.verify_recovery(after, report)
    elif mode == "--git-update":
        git_options.verify_update(after, report)
    elif mode in ("--files", "--assists", "--build"):
        if after[:2] != before[:2] or after[3] != before[3]:
            raise RuntimeError("Creating the new file modified existing files or the index")
        report["tracked_and_index_unchanged"] = True
    elif after != before:
        raise RuntimeError("Settings test changed the repository")
    elif mode == "--repository-refs":
        report["workspace_unchanged"] = True
    else:
        report["unchanged"] = True
    return report


if __name__ == "__main__":
    ctypes.windll.user32.SetProcessDPIAware()
    dest = Path(sys.argv[2]).resolve()
    dest.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(dir=dest) as folder:
        result = exercise(Path(sys.argv[1]).resolve(), dest, Path(folder), sys.argv[3] if len(sys.argv) > 3 else "")
    (dest/"result.json").write_text(json.dumps(result, indent=2)+"\n", newline="\n")
    print(result)
