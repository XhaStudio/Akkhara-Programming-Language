#!/usr/bin/env python3
"""fcli - interactive file manager for the current directory."""

import shutil, os 
from pathlib import Path

import psutil

ROOT = Path.cwd().resolve()
SELF = Path(__file__).resolve() if "__file__" in globals() else None

JUNK_NAMES = {".DS_Store", "Thumbs.db"}
JUNK_SUFFIXES = {".tmp", ".bak", ".log", ".swp", ".old"}
JUNK_DIRS = {"__pycache__"}
GB = 1024 ** 3


# ---------- helpers ----------

def iter_files():
    """Yield every regular file under ROOT, excluding this script."""
    for p in ROOT.rglob("*"):
        if p.is_file() and not p.is_symlink() and p != SELF:
            yield p


def human(n: float) -> str:
    for unit in ("B", "KB", "MB", "GB", "TB"):
        if n < 1024 or unit == "TB":
            return f"{n:.2f} {unit}" if unit != "B" else f"{int(n)} B"
        n /= 1024


def bar(percent: float, width: int = 20) -> str:
    percent = max(0.0, min(percent, 100.0))
    filled = int(width * percent / 100)
    return f"[{'#' * filled}{'-' * (width - filled)}] {percent:5.2f}%"


def parse_list(text: str) -> list[str]:
    """Split 'a, b, c' into ['a', 'b', 'c'], ignoring empty items."""
    return [item.strip() for item in text.split(",") if item.strip()]


def resolve(arg: str) -> Path:
    """Resolve an argument to a path inside ROOT, or raise."""
    path = (ROOT / arg).resolve()
    try:
        path.relative_to(ROOT)
    except ValueError:
        raise ValueError(f"'{arg}' is outside the current directory")
    if path == SELF:
        raise ValueError("refusing to touch the script itself")
    if not path.exists():
        raise ValueError(f"not found: {arg}")
    return path


def rel(p: Path) -> str:
    return str(p.relative_to(ROOT))


def dir_size(path: Path) -> int:
    return sum(f.stat().st_size for f in path.rglob("*") if f.is_file())


# ---------- commands ----------

def cmd_show(_: str) -> None:
    files = sorted(iter_files())
    if not files:
        print("(no files)")
        return
    total = 0
    for f in files:
        size = f.stat().st_size
        total += size
        print(f"  {human(size):>10}  {rel(f)}")
    print(f"\n{len(files)} file(s), {human(total)} total")


def cmd_clean(arg: str) -> None:
    if not arg:
        print("usage: /clean <obj_path>, <obj_path>, ...   or   /clean *")
        return

    if arg == "*":
        files = list(iter_files())
        if not files:
            print("nothing to delete")
            return
        answer = input(f"Delete ALL {len(files)} file(s) in {ROOT}? Type 'yes' to confirm: ")
        if answer.strip().lower() != "yes":
            print("cancelled")
            return
        for f in files:
            f.unlink()
        print(f"deleted {len(files)} file(s)")
        return

    for arg_path in parse_list(arg):
        try:
            target = resolve(arg_path)
            if target.is_dir() and not target.is_symlink():
                shutil.rmtree(target)
                print(f"deleted directory: {rel(target)}")
            else:
                target.unlink()
                print(f"deleted: {rel(target)}")
        except (ValueError, OSError) as exc:
            print(f"skipped '{arg_path}': {exc}")


def cmd_scan(_: str) -> None:
    candidates: dict[Path, str] = {}

    for f in iter_files():
        if f.name in JUNK_NAMES:
            candidates[f] = "junk file"
        elif f.suffix.lower() in JUNK_SUFFIXES or f.name.endswith("~"):
            candidates[f] = "temp/backup"
        elif f.stat().st_size == 0:
            candidates[f] = "empty file"
        elif any(part in JUNK_DIRS for part in f.relative_to(ROOT).parts):
            candidates[f] = "cache"

    if not candidates:
        print("no unneeded files detected")
        return

    total = 0
    for f, reason in sorted(candidates.items()):
        size = f.stat().st_size
        total += size
        print(f"  {reason:<12} {human(size):>10}  {rel(f)}")
    print(f"\n{len(candidates)} candidate(s), {human(total)} reclaimable")
    print("Nothing was deleted. Use /clean <path> to remove any of these.")


def cmd_info(arg: str) -> None:
    if not arg:
        print("usage: /info <obj_path>, <obj_path>, ...")
        return

    disk_total = shutil.disk_usage(ROOT).total
    for arg_path in parse_list(arg):
        try:
            p = resolve(arg_path)
        except ValueError as exc:
            print(f"skipped '{arg_path}': {exc}")
            continue

        if p.is_symlink():
            kind = "symlink"
            size = p.lstat().st_size
        elif p.is_dir():
            kind = "directory"
            size = dir_size(p)
        else:
            kind = "file"
            size = p.stat().st_size

        pct = size / disk_total * 100 if disk_total else 0.0
        print(f"name:    {p.name}")
        print(f"path:    {rel(p)}")
        print(f"type:    {kind}")
        print(f"size:    {human(size)}")
        print(f"storage: {bar(pct)} of disk")
        print()


def cmd_rp(_: str) -> None:
    ram = psutil.virtual_memory()
    disk = psutil.disk_usage(str(ROOT))
    cpu_pct = psutil.cpu_percent(interval=1)
    load = ", ".join(f"{x:.2f}" for x in psutil.getloadavg())

    print("RAM")
    print(f"  Total     {ram.total / GB:>8.2f} GB")
    print(f"  Used      {ram.used / GB:>8.2f} GB")
    print(f"  Available {ram.available / GB:>8.2f} GB")
    print(f"  Usage     {bar(ram.percent)}")

    print(f"\nDisk ({ROOT})")
    print(f"  Total     {disk.total / GB:>8.2f} GB")
    print(f"  Used      {disk.used / GB:>8.2f} GB")
    print(f"  Free      {disk.free / GB:>8.2f} GB")
    print(f"  Usage     {bar(disk.percent)}")

    print("\nCPU")
    print(f"  Cores     {psutil.cpu_count(logical=False)} physical / {psutil.cpu_count(logical=True)} logical")
    print(f"  Usage     {bar(cpu_pct)}")
    print(f"  Load avg  {load}  (1m, 5m, 15m)")


COMMANDS = {
    "/show": cmd_show,
    "/clean": cmd_clean,
    "/scan": cmd_scan,
    "/info": cmd_info,
    "/rp": cmd_rp,

    "show": cmd_show,
    "clean": cmd_clean,
    "scan": cmd_scan,
    "info": cmd_info,
    "rp": cmd_rp
}

def clear():
    os.system('cls' if os.name=='nt' else 'clear')


def main() -> int:
    print(f"fcli - working in {ROOT}")
    print("Commands: /show, /clean <paths>|*, /scan, /info <paths>, /rp, /exit")

    while True:
        try:
            line = input("fcli> ").strip()
        except (EOFError, KeyboardInterrupt):
            print()
            break

        if not line:
            continue

        cmd, _, rest = line.partition(" ")

        if cmd == "/exit":
            break

        if cmd == "clear" or "/clear":
            clear()

        handler = COMMANDS.get(cmd)
        if handler is None:
            print(f"unknown command: {cmd}")
            continue

        try:
            handler(rest.strip())
        except Exception as exc:
            print(f"error: {exc}")

    print("bye")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())