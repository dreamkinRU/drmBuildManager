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


ACL_MANIFEST = TAURI / "target/dbm-permissions-v1.json"


def permissions_digest(root, pin):
    directory = root / TAURI / "permissions"
    files = {}
    if directory.is_symlink() or not directory.resolve().is_relative_to(root):
        raise ValueError("Invalid permissions path")
    for path in directory.rglob("*"):
        if path.is_symlink() or not path.resolve().is_relative_to(directory):
            raise ValueError("Unexpected permission path")
        files[path.relative_to(directory).as_posix()] = (
            None if path.is_dir() else hashlib.sha256(path.read_bytes()).hexdigest())
    return json.dumps({"pin": pin, "files": files}, sort_keys=True)


def record_permissions(root, pin):
    if git(root, "rev-parse", "HEAD").decode().strip() != pin:
        raise ValueError("Studio pin changed during build")
    git(root, "diff", "--quiet", "HEAD", "--", (TAURI / "permissions").as_posix())
    data = permissions_digest(root, pin)
    (root / ACL_MANIFEST).write_text(data, encoding="utf-8")
    print(f"Recorded {len(json.loads(data)['files'])} permission entries with the native target")


def restore(root, pin, paired=False):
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
        # Only the archive containing both target and Tauri-generated permissions
        # can supply untracked command definitions. Never accept arbitrary extras.
        manifest = root / ACL_MANIFEST
        if paired and name == "permissions" and manifest.is_file():
            if manifest.read_text(encoding="utf-8") != permissions_digest(root, pin):
                raise ValueError("Tauri permissions differ from the cached target")
        elif any(p.is_symlink() or not p.resolve().is_relative_to(folder)
                 or (not p.is_dir() and p not in tracked) for p in members):
            continue
        for path in [*members, folder]:
            set_time(path, stamp)
        print(f"Restored ACL directory {name} with {len(members)} entries")
    print(f"Restored {count} tracked build input timestamps for {pin}")


def generated(root, pin, record, refresh=False):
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
    if record:
        manifest.parent.mkdir(parents=True, exist_ok=True)
        manifest.write_text(json.dumps(current, sort_keys=True), encoding="utf-8")
        print(f"Recorded {len(files)} generated inputs with the Studio target")
    elif not manifest.is_file() or json.loads(manifest.read_text(encoding="utf-8")) != current:
        print("Generated inputs changed or unknown, leaving timestamps fresh")
        if refresh:
            manifest.parent.mkdir(parents=True, exist_ok=True)
            manifest.write_text(json.dumps(current, sort_keys=True), encoding="utf-8")
            print(f"Recorded {len(files)} current generated inputs before Cargo; target saved only after acceptance")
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
        restore(root, pin, os.environ.get("PAIRED_PERMISSIONS") == "true")
    elif sys.argv[3] == "permissions":
        record_permissions(root, pin)
    else:
        generated(root, pin, {"record": True, "check": False, "check-record": False}[sys.argv[3]], refresh=sys.argv[3] == "check-record")
