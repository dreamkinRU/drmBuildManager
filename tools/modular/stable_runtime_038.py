"""Материализация только закреплённого комплекта Stable. Никогда не загружает Desktop."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import tempfile
import urllib.request

SHA = "e87b15867672b87f578d87f13bb13114972c3edb"
TAG = "v0.1.38"
FILES = ("drm-stdio-local-worker.exe", "ggml-base.dll", "ggml-cpu.dll", "ggml-vulkan.dll",
         "ggml.dll", "llama-common.dll", "llama.dll")


def valid(path, spec):
    if path.is_symlink() or not path.is_file() or path.stat().st_size != spec["size"]:
        return False
    with path.open("rb") as stream:
        sha = hashlib.sha256()
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            sha.update(block)
    return sha.hexdigest() == spec["sha256"]


def materialize(pin, root, offline=False, opener=urllib.request.urlopen):
    if (pin["repository"], pin["tag"], pin["sourceSha"]) != ("dreamkinRU/drmLLMstudio", TAG, SHA):
        raise ValueError("Неверная версия Studio")
    if set(pin["assets"]) != set(FILES):
        raise ValueError("Неверный комплект Runtime")
    workspace = Path.cwd().resolve()
    if not root.resolve().is_relative_to(workspace):
        raise ValueError("Runtime вне рабочей копии")
    cache, output = root / "cache", root / "candidate"
    for folder in (root, cache, output):
        folder.mkdir(parents=True, exist_ok=True)
        if folder.is_symlink() or folder.resolve().parent != folder.parent.resolve():
            raise ValueError("Недопустимый путь Runtime")
    for name in FILES:
        spec = pin["assets"][name]
        src, dest = cache / name, output / name
        if not valid(src, spec):
            if offline:
                raise ValueError("Повреждение или отсутствие кэша " + name)
            with tempfile.TemporaryDirectory(dir=cache) as tmp:
                stage = Path(tmp) / name
                url = f'https://github.com/{pin["repository"]}/releases/download/{TAG}/{name}'
                with opener(url, timeout=90) as response, stage.open("xb") as file:
                    left = spec["size"]
                    while left:
                        data = response.read(min(left, 1024 * 1024))
                        if not data:
                            raise ValueError("Неполный файл " + name)
                        file.write(data)
                        left -= len(data)
                    if response.read(1):
                        raise ValueError("Превышен размер " + name)
                if not valid(stage, spec):
                    raise ValueError("Неверная SHA-256 " + name)
                stage.replace(src)
        if not valid(dest, spec):
            with tempfile.TemporaryDirectory(dir=output) as tmp:
                stage = Path(tmp) / name
                shutil.copyfile(src, stage)
                if not valid(stage, spec):
                    raise ValueError("Повреждённая копия " + name)
                stage.replace(dest)
        print(f"Studio {TAG} {name} sha256={spec['sha256']}")


if __name__ == "__main__":
    pin = json.loads(Path(__file__).with_name("studio-stable-038.json").read_text("utf-8"))
    materialize(pin, Path("target/dbm-stable-038"), os.getenv("DBM_OFFLINE") == "1")
