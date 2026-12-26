"""Download only missing pinned assets, then verify the complete package."""
import json
from pathlib import Path
import tempfile
import urllib.request
import import_release as adapter

def acquire(pin_path, cache, output):
    pin = json.loads(pin_path.read_text(encoding="utf-8"))
    expected = set(adapter.BASE + adapter.RUNTIME + adapter.SKIN + ("SHA256SUMS.txt",))
    if pin["repository"] != "dreamkinRU/drmLLMstudio" or set(pin["assets"]) != expected:
        raise ValueError("Unexpected release inventory")
    cache.mkdir(parents=True, exist_ok=True)
    for name, entry in pin["assets"].items():
        target = cache / name
        def valid(path):
            return path.is_file() and not path.is_symlink() and path.stat().st_size == entry["size"] and adapter.digest(path) == entry["sha256"]
        if valid(target):
            continue
        with tempfile.TemporaryDirectory(dir=cache) as temp:
            candidate = Path(temp) / name
            url = f'https://github.com/{pin["repository"]}/releases/download/{pin["tag"]}/{name}'
            with urllib.request.urlopen(url, timeout=60) as response, candidate.open("wb") as stream:
                remaining = entry["size"]
                while remaining:
                    chunk = response.read(min(65536, remaining))
                    if not chunk:
                        raise ValueError("Truncated asset")
                    stream.write(chunk)
                    remaining -= len(chunk)
                if response.read(1):
                    raise ValueError("Oversized asset")
            if not valid(candidate):
                raise ValueError("Asset digest mismatch")
            candidate.replace(target)
    # A cached installation is accepted only when every file still matches
    # the externally pinned release. Never silently accept a modified DLL.
    if output.exists():
        if output.is_symlink() or not output.is_dir():
            raise ValueError("Invalid modular output directory")
        adapter.verify(output, pin["assets"]["SHA256SUMS.txt"]["sha256"], pin["assets"]["drmSkinStudio.zip.sha256"]["sha256"])
        for name, entry in pin["assets"].items():
            if not valid(output / name):
                raise ValueError(f"Existing modular output differs from pinned release: {name}")
        return
    adapter.stage(cache, output, pin["assets"]["SHA256SUMS.txt"]["sha256"], pin["assets"]["drmSkinStudio.zip.sha256"]["sha256"])

if __name__ == "__main__":
    import argparse
    p = argparse.ArgumentParser()
    for name in ("pin", "cache", "output"):
        p.add_argument(name, type=Path)
    a = p.parse_args()
    acquire(a.pin, a.cache, a.output)
