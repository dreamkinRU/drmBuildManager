"""Preserve Cargo freshness in the disposable, pinned Studio CI checkout."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys


DESKTOP = Path("apps/desktop")
TAURI = DESKTOP / "src-tauri"
MANIFEST = TAURI / "target/dbm-generated-v1.json"


def git(root, *args):
    return subprocess.check_output(["git", "-C", str(root), *args])


def verify(root, pin):
    if git(root, "rev-parse", "HEAD").decode().strip() != pin:
        raise ValueError("Studio checkout does not match the cached profile")
    git(root, "diff", "--quiet", "HEAD", "--")
    return int(git(root, "show", "-s", "--format=%ct", "HEAD"))


def set_time(path, stamp):
    os.utime(path, (path.stat().st_atime, stamp))


def restore(root, pin):
    stamp = verify(root, pin)
    count = 0
    # Cargo also tracks include_str!("schema.sql") and Tauri configuration.
    tracked = {root / name.decode("utf-8") for name in
               git(root, "ls-files", "-z", "--", "*.rs", "Cargo.toml", "*/Cargo.toml",
                   "Cargo.lock", "*/Cargo.lock", "crates/", TAURI.as_posix() + "/",
                   "apps/desktop/launch-trust/").split(b"\0") if name}
    for path in tracked:
        if path.is_symlink() or not path.is_file() or not path.resolve().is_relative_to(root):
            continue
        set_time(path, stamp)
        count += 1
    # Tauri monitors ACL directories as well as individual files. A checkout
    # creates fresh directory entries even if every child is unchanged.
    for name in ("capabilities", "permissions"):
        folder = root / TAURI / name
        if not folder.is_dir() or folder.is_symlink() or not folder.resolve().is_relative_to(root):
            continue
        members = list(folder.rglob("*"))
        if any(p.is_symlink() or not p.resolve().is_relative_to(folder)
               or (not p.is_dir() and p not in tracked) for p in members):
            continue
        for directory in [folder, *(p for p in members if p.is_dir())]:
            set_time(directory, stamp)
            print(f"Restored tracked ACL directory {directory.name}")
    print(f"Restored {count} tracked build input timestamps for {pin}")


def generated(root, pin, record):
    """Match the entire generated input set against the same target archive."""
    stamp = verify(root, pin)
    dist = root / DESKTOP / "dist"
    paths = [root / TAURI / "icons/icon.ico",
             root / TAURI / "binaries/drm-stdio-local-worker-x86_64-pc-windows-msvc.exe"]
    if not (dist / "index.html").is_file():
        raise ValueError("Desktop distribution missing")
    paths.extend(dist.rglob("*"))
    paths.append(dist)
    files = {}
    for path in paths:
        if path.is_symlink() or not path.resolve(strict=True).is_relative_to(root):
            raise ValueError(f"Unexpected generated input: {path}")
        key = path.relative_to(root).as_posix()
        if path.is_dir():
            files[key] = None
        else:
            with path.open("rb") as stream:
                files[key] = hashlib.file_digest(stream, "sha256").hexdigest()
    current = {"pin": pin, "files": files}
    manifest = root / MANIFEST
    for output in (root / TAURI / "target/release/build").glob("drm-desktop-*/output"):
        for line in output.read_text(encoding="utf-8").splitlines():
            if line.startswith("cargo:rerun-if-changed="):
                watched = root / TAURI / line.split("=", 1)[1]
                if watched.resolve().is_relative_to(root):
                    state = ("missing" if not watched.exists() else
                             "newer" if watched.stat().st_mtime > output.stat().st_mtime else "unchanged")
                    print(f"Tauri input {watched.name} {state}")
    if record:
        manifest.parent.mkdir(parents=True, exist_ok=True)
        manifest.write_text(json.dumps(current, sort_keys=True), encoding="utf-8")
        print(f"Recorded {len(files)} generated inputs with the Studio target")
    elif not manifest.is_file() or json.loads(manifest.read_text(encoding="utf-8")) != current:
        print("Generated inputs changed or unknown, leaving timestamps fresh")
    else:
        for path in paths:
            set_time(path, stamp)
        for folder in (root / TAURI / "icons", root / TAURI / "binaries"):
            if not folder.is_symlink() and all(p in paths for p in folder.iterdir()):
                set_time(folder, stamp)
        print(f"Verified {len(files)} generated inputs against cached SHA256 manifest")


if __name__ == "__main__":
    root = Path(sys.argv[1]).resolve()
    pin = json.loads(Path(sys.argv[2]).read_text(encoding="utf-8-sig"))["sourceSha"]
    if len(sys.argv) == 3:
        restore(root, pin)
    else:
        generated(root, pin, {"record": True, "check": False}[sys.argv[3]])
