"""Check the native Windows dock on a disposable repository and configuration."""

import argparse
import ctypes
import json
import os
from pathlib import Path
import struct
import subprocess
import time
from ctypes import wintypes

from PIL import Image, ImageGrab


def window_for(pid, expected_title="Rebased"):
    found = []
    user = ctypes.windll.user32

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def visit(hwnd, _):
        owner = wintypes.DWORD()
        user.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        if owner.value == pid and user.IsWindowVisible(hwnd):
            title = ctypes.create_unicode_buffer(256)
            user.GetWindowTextW(hwnd, title, len(title))
            if title.value == expected_title or (expected_title == "Rebased" and title.value == "Rivet"):
                found.append(hwnd)
        return True

    user.EnumWindows(visit, 0)
    return found[0] if found else None


def capture(hwnd, path, expected_pid):
    user = ctypes.windll.user32
    rect = wintypes.RECT()
    origin = wintypes.POINT()
    if not user.GetClientRect(hwnd, ctypes.byref(rect)) or not user.ClientToScreen(hwnd, ctypes.byref(origin)):
        raise RuntimeError("No client rectangle")
    bounds = (origin.x, origin.y, origin.x + rect.right, origin.y + rect.bottom)
    helper = os.environ.get("REBASED_FRAME")
    if helper:
        owner = wintypes.DWORD()
        user.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        if owner.value != expected_pid:
            raise RuntimeError("Test window changed owner")
        packet = subprocess.check_output([helper, str(hwnd), str(expected_pid)], timeout=25)
        width, height = struct.unpack_from("<II", packet)
        if len(packet) != 8 + 4 * width * height:
            raise RuntimeError("Incomplete window frame")
        image = Image.frombytes("RGB", (width, height), packet[8:], "raw", "BGRX")
        frame = wintypes.RECT()
        if ctypes.windll.dwmapi.DwmGetWindowAttribute(hwnd, 9, ctypes.byref(frame), ctypes.sizeof(frame)):
            raise RuntimeError("Missing DWM frame bounds")
        x, y = origin.x - frame.left, origin.y - frame.top
        if min(x, y) >= 0 and x + rect.right <= width and y + rect.bottom <= height:
            image = image.crop((x, y, x + rect.right, y + rect.bottom))
        elif (width, height) != (rect.right, rect.bottom):
            raise RuntimeError(f"Window and client bounds disagree {image.size} {bounds} {x} {y}")
    else:
        if user.GetForegroundWindow() != hwnd or user.IsIconic(hwnd):
            raise RuntimeError("Test window lost focus")
        if min(bounds) < 0 or bounds[2] > user.GetSystemMetrics(0) or bounds[3] > user.GetSystemMetrics(1):
            raise RuntimeError(f"Test window exceeds the primary display {bounds}")
        image = ImageGrab.grab(bbox=bounds)
        if user.GetForegroundWindow() != hwnd:
            raise RuntimeError("Test window lost focus during capture")
    if image.getcolors(16) is not None:
        raise RuntimeError("Invalid capture")
    image.save(path)
    return {"client": bounds, "dpi": user.GetDpiForWindow(hwnd), "source": "window" if helper else "client"}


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
            capture(hwnd, out / f"{mode}-{name}.png", process.pid)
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
