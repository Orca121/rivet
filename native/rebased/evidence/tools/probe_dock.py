"""Check the native Windows dock on a disposable repository and configuration."""

import argparse
import ctypes
import json
import os
from pathlib import Path
import subprocess
import time
from ctypes import wintypes

from PIL import ImageGrab


def window_for(pid):
    found = []
    user = ctypes.windll.user32

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def visit(hwnd, _):
        owner = wintypes.DWORD()
        user.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        if owner.value == pid and user.IsWindowVisible(hwnd):
            title = ctypes.create_unicode_buffer(256)
            user.GetWindowTextW(hwnd, title, len(title))
            if title.value == "Rebased":
                found.append(hwnd)
        return True

    user.EnumWindows(visit, 0)
    return found[0] if found else None


def run(args, mode, restart):
    out = args.out
    config = out / "settings.txt"
    if not restart:
        config.write_text(f"theme=dark\nenable_indexing=false\nlog_in_editor={str(mode == 'editor').lower()}\n")
    env = dict(os.environ, REBASED_CONFIG=str(config), GIT_OPTIONAL_LOCKS="0")
    env.pop("REBASED_TERMINAL_COMMAND", None)
    env["REBASED_START"] = "status" if restart else "log"
    process = subprocess.Popen([args.exe, args.repo], env=env)
    hwnd = None
    try:
        for _ in range(200):
            hwnd = window_for(process.pid)
            if hwnd or process.poll() is not None:
                break
            time.sleep(0.1)
        if not hwnd:
            raise RuntimeError(f"No Rebased window, exit {process.poll()}")
        user = ctypes.windll.user32
        for key, name in ([(None, "restart")] if restart else [(None, "log"), ("3", "diff")]):
            if key:
                user.PostMessageW(hwnd, 0x100, ord(key), 1)
                user.PostMessageW(hwnd, 0x101, ord(key), 0xC0000001)
            time.sleep(2)
            if window_for(process.pid) != hwnd or user.IsHungAppWindow(hwnd):
                raise RuntimeError("Window stopped responding")
            rect = wintypes.RECT()
            origin = wintypes.POINT()
            if not user.GetClientRect(hwnd, ctypes.byref(rect)) or not user.ClientToScreen(hwnd, ctypes.byref(origin)):
                raise RuntimeError("No client rectangle")
            if user.GetForegroundWindow() != hwnd:
                print(mode, name, "capture skipped after focus change")
                continue
            image = ImageGrab.grab(bbox=(origin.x, origin.y, origin.x + rect.right, origin.y + rect.bottom))
            if not image.getbbox() or user.GetForegroundWindow() != hwnd:
                raise RuntimeError("Invalid capture")
            image.save(out / f"{mode}-{name}.png")
    finally:
        if hwnd and window_for(process.pid) == hwnd:
            ctypes.windll.user32.PostMessageW(hwnd, 0x10, 0, 0)
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.terminate()
            process.wait()
            raise
    if process.returncode:
        raise RuntimeError(f"Rebased exited with {process.returncode}")
    layout = config.with_suffix(f".{mode}.dock.json")
    if layout.exists():
        state = json.loads(layout.read_bytes())
        print(mode, restart, state["center"]["children"][-1]["info"])


if __name__ == "__main__":
    ctypes.windll.user32.SetProcessDPIAware()
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    args.out = args.out.resolve()
    args.out.mkdir(parents=True, exist_ok=False)
    for mode in ("tool", "editor"):
        run(args, mode, False)
        run(args, mode, True)
