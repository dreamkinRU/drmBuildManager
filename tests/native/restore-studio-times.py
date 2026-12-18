"""Restore timestamps only for clean Rust inputs of the exact cached Studio pin."""
import json
import os
from pathlib import Path
import subprocess
import sys


def restore(root, pin):
    def git(*args):
        return subprocess.check_output(["git", "-C", str(root), *args])

    if git("rev-parse", "HEAD").decode().strip() != pin:
        raise ValueError("Studio checkout does not match the cached profile")
    git("diff", "--quiet", "HEAD", "--")
    stamp = int(git("show", "-s", "--format=%ct", "HEAD"))
    count = 0
    for name in git("ls-files", "-z", "--", "*.rs", "Cargo.toml", "*/Cargo.toml",
                    "Cargo.lock", "*/Cargo.lock").split(b"\0"):
        if not name:
            continue
        path = root / name.decode("utf-8")
        if path.is_symlink() or not path.is_file() or not path.resolve().is_relative_to(root):
            continue
        os.utime(path, (path.stat().st_atime, stamp))
        count += 1
    print(f"Restored {count} tracked Rust input timestamps for {pin}")


if __name__ == "__main__":
    profile = json.loads(Path(sys.argv[2]).read_text(encoding="utf-8-sig"))
    restore(Path(sys.argv[1]).resolve(), profile["sourceSha"])
