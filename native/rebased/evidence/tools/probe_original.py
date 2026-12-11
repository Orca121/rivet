"""Measure the original Rebased process from launch to the first screen.

The probe starts the product, samples the process tree every 10 ms, records
the first visible window and the first window that names the repository, and
saves screenshots after the main window appears.

Usage:
    python probe_original.py --exe <rebased64.exe> --repo <path> --seconds 40 --out <dir>

The output has `samples.jsonl`, `summary.json` and the screenshots.
"""

from __future__ import annotations

import argparse
import ctypes
import json
import subprocess
import time
from ctypes import wintypes
from pathlib import Path

try:
    from PIL import ImageGrab
except ImportError:  # pragma: no cover - the probe reports the gap
    ImageGrab = None

user32 = ctypes.WinDLL("user32", use_last_error=True)
kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
psapi = ctypes.WinDLL("psapi", use_last_error=True)

TH32CS_SNAPPROCESS = 0x2
PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
MAX_PATH = 260


class PROCESSENTRY32W(ctypes.Structure):
    _fields_ = [
        ("dwSize", wintypes.DWORD),
        ("cntUsage", wintypes.DWORD),
        ("th32ProcessID", wintypes.DWORD),
        ("th32DefaultHeapID", ctypes.c_size_t),
        ("th32ModuleID", wintypes.DWORD),
        ("cntThreads", wintypes.DWORD),
        ("th32ParentProcessID", wintypes.DWORD),
        ("pcPriClassBase", ctypes.c_long),
        ("dwFlags", wintypes.DWORD),
        ("szExeFile", wintypes.WCHAR * MAX_PATH),
    ]


class PROCESS_MEMORY_COUNTERS_EX(ctypes.Structure):
    _fields_ = [
        ("cb", wintypes.DWORD),
        ("PageFaultCount", wintypes.DWORD),
        ("PeakWorkingSetSize", ctypes.c_size_t),
        ("WorkingSetSize", ctypes.c_size_t),
        ("QuotaPeakPagedPoolUsage", ctypes.c_size_t),
        ("QuotaPagedPoolUsage", ctypes.c_size_t),
        ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
        ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
        ("PagefileUsage", ctypes.c_size_t),
        ("PeakPagefileUsage", ctypes.c_size_t),
        ("PrivateUsage", ctypes.c_size_t),
    ]


class FILETIME(ctypes.Structure):
    _fields_ = [("dwLowDateTime", wintypes.DWORD), ("dwHighDateTime", wintypes.DWORD)]


WNDENUMPROC = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)


def process_table() -> list[tuple[int, int, str]]:
    snapshot = kernel32.CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)
    if snapshot == -1:
        return []
    entry = PROCESSENTRY32W()
    entry.dwSize = ctypes.sizeof(entry)
    rows: list[tuple[int, int, str]] = []
    if kernel32.Process32FirstW(snapshot, ctypes.byref(entry)):
        while True:
            rows.append((entry.th32ProcessID, entry.th32ParentProcessID, entry.szExeFile))
            if not kernel32.Process32NextW(snapshot, ctypes.byref(entry)):
                break
    kernel32.CloseHandle(snapshot)
    return rows


def tree_pids(root: int) -> list[int]:
    rows = process_table()
    children: dict[int, list[int]] = {}
    for pid, parent, _name in rows:
        children.setdefault(parent, []).append(pid)
    result = [root]
    index = 0
    while index < len(result):
        result.extend(children.get(result[index], []))
        index += 1
    return result


def process_memory(pid: int) -> tuple[int, int, float] | None:
    handle = kernel32.OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, False, pid)
    if not handle:
        return None
    try:
        counters = PROCESS_MEMORY_COUNTERS_EX()
        counters.cb = ctypes.sizeof(counters)
        if not psapi.GetProcessMemoryInfo(handle, ctypes.byref(counters), counters.cb):
            return None
        created, exited, kernel, user = FILETIME(), FILETIME(), FILETIME(), FILETIME()
        cpu = 0.0
        if kernel32.GetProcessTimes(handle, ctypes.byref(created), ctypes.byref(exited), ctypes.byref(kernel), ctypes.byref(user)):
            to_seconds = 1e-7
            cpu = (
                (kernel.dwHighDateTime << 32 | kernel.dwLowDateTime)
                + (user.dwHighDateTime << 32 | user.dwLowDateTime)
            ) * to_seconds
        return counters.WorkingSetSize, counters.PrivateUsage, cpu
    finally:
        kernel32.CloseHandle(handle)


def windows() -> list[dict]:
    result: list[dict] = []

    def callback(hwnd, _param):
        if not user32.IsWindowVisible(hwnd):
            return True
        length = user32.GetWindowTextLengthW(hwnd)
        title = ctypes.create_unicode_buffer(length + 1)
        user32.GetWindowTextW(hwnd, title, length + 1)
        pid = wintypes.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
        rect = wintypes.RECT()
        user32.GetWindowRect(hwnd, ctypes.byref(rect))
        result.append(
            {
                "hwnd": int(hwnd),
                "pid": pid.value,
                "title": title.value,
                "rect": [rect.left, rect.top, rect.right, rect.bottom],
            }
        )
        return True

    user32.EnumWindows(WNDENUMPROC(callback), 0)
    return result


def press_enter() -> None:
    user32.keybd_event(0x0D, 0, 0, 0)
    user32.keybd_event(0x0D, 0, 2, 0)


def click(x: int, y: int) -> None:
    user32.SetCursorPos(x, y)
    time.sleep(0.05)
    user32.mouse_event(0x0002, 0, 0, 0, 0)
    user32.mouse_event(0x0004, 0, 0, 0, 0)


def raise_window(hwnd: int) -> None:
    flags = 0x0002 | 0x0001  # SWP_NOMOVE | SWP_NOSIZE
    user32.SetWindowPos(hwnd, -1, 0, 0, 0, 0, flags)  # HWND_TOPMOST
    user32.SetWindowPos(hwnd, -2, 0, 0, 0, 0, flags)  # HWND_NOTOPMOST
    user32.BringWindowToTop(hwnd)


def screenshot(hwnd: int, path: Path) -> bool:
    if ImageGrab is None:
        return False
    rect = wintypes.RECT()
    user32.GetWindowRect(hwnd, ctypes.byref(rect))
    box = (rect.left, rect.top, rect.right, rect.bottom)
    if box[2] <= box[0] or box[3] <= box[1]:
        return False
    raise_window(hwnd)
    time.sleep(0.25)
    image = ImageGrab.grab(bbox=box, all_screens=True)
    image.save(path)
    return True


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--seconds", type=float, default=40.0)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--property-file", type=Path)
    parser.add_argument("--accept-trust", action="store_true", help="press Enter on the trust prompt once")
    parser.add_argument("--trust-click", type=int, nargs=2, metavar=("X", "Y"), help="click this screen point on the trust prompt")
    args = parser.parse_args()

    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    repo_name = args.repo.name
    env = dict(**__import__("os").environ)
    if args.property_file:
        env["REBASED_PROPERTIES"] = str(args.property_file)

    t0 = time.perf_counter()
    process = subprocess.Popen([str(args.exe), str(args.repo.resolve())], cwd=str(args.exe.parent), env=env)

    samples: list[dict] = []
    seen_windows: dict[int, dict] = {}
    first_any = None
    first_main = None
    shots: list[dict] = []
    next_tree = 0.0
    known_pids = [process.pid]
    trust_accepted_ms = None

    with (out / "samples.jsonl").open("w", encoding="utf-8") as stream:
        while True:
            now = time.perf_counter()
            elapsed_ms = (now - t0) * 1000
            if elapsed_ms > args.seconds * 1000:
                break
            if now >= next_tree:
                known_pids = tree_pids(process.pid)
                next_tree = now + 0.1

            working = private = 0
            cpu = 0.0
            rows = []
            for pid in known_pids:
                memory = process_memory(pid)
                if memory:
                    rows.append({"pid": pid, "work": memory[0], "private": memory[1], "cpu": memory[2]})
                    working += memory[0]
                    private += memory[1]
                    cpu += memory[2]

            for window in windows():
                if window["pid"] not in known_pids:
                    continue
                entry = seen_windows.get(window["hwnd"])
                if entry is None:
                    entry = dict(window, elapsed_ms=elapsed_ms)
                    seen_windows[window["hwnd"]] = entry
                elif entry["title"] != window["title"]:
                    entry["title"] = window["title"]
                    entry["title_ms"] = elapsed_ms
                if first_any is None and window["title"]:
                    first_any = dict(window, elapsed_ms=elapsed_ms)
                title = window["title"].lower()
                if args.accept_trust and trust_accepted_ms is None and "trust and open project" in title:
                    if ImageGrab is not None:
                        screenshot(window["hwnd"], out / "trust-dialog.png")
                    user32.SetForegroundWindow(window["hwnd"])
                    time.sleep(0.2)
                    if args.trust_click:
                        click(*args.trust_click)
                    else:
                        press_enter()
                    trust_accepted_ms = elapsed_ms
                if first_main is None and repo_name.lower() in title and "trust and open project" not in title:
                    first_main = dict(window, elapsed_ms=elapsed_ms)
                    if ImageGrab is not None:
                        for delay in (0.5, 2.0, 5.0):
                            shots.append({"delay_s": delay, "hwnd": window["hwnd"], "elapsed_ms": elapsed_ms})

            sample = {
                "ms": round(elapsed_ms, 1),
                "working_set": working,
                "private_bytes": private,
                "cpu_seconds": round(cpu, 3),
                "pids": rows,
            }
            samples.append(sample)
            stream.write(json.dumps(sample) + "\n")
            time.sleep(0.01)

    for shot in shots:
        path = out / f"shot-{shot['delay_s']:.1f}s.png"
        if screenshot(shot["hwnd"], path):
            shot["path"] = path.name
        shot.pop("hwnd", None)

    subprocess.run(["taskkill", "/PID", str(process.pid), "/T", "/F"], capture_output=True)

    peak = max((sample["working_set"] for sample in samples), default=0)
    peak_private = max((sample["private_bytes"] for sample in samples), default=0)
    summary = {
        "exe": str(args.exe),
        "repo": str(args.repo),
        "seconds": args.seconds,
        "first_titled_window_ms": None if first_any is None else round(first_any["elapsed_ms"], 1),
        "first_main_window_ms": None if first_main is None else round(first_main["elapsed_ms"], 1),
        "first_main_title": None if first_main is None else first_main["title"],
        "trust_accepted_ms": None if trust_accepted_ms is None else round(trust_accepted_ms, 1),
        "windows": list(seen_windows.values()),
        "peak_working_set_bytes": peak,
        "peak_private_bytes": peak_private,
        "samples": len(samples),
        "screenshots": shots,
    }
    (out / "summary.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({key: summary[key] for key in ("first_titled_window_ms", "first_main_window_ms", "first_main_title", "peak_working_set_bytes", "peak_private_bytes")}, indent=2))


if __name__ == "__main__":
    main()
