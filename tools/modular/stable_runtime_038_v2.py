"""Материализация только закреплённого комплекта Stable. Никогда не загружает Desktop."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import tempfile
import http.client
import socket
import ssl
import time
import urllib.error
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


# Limit retries to transient transport failures. A rejected certificate,
# HTTP 4xx (except 408/429), malformed size or bad digest is never trusted.
ATTEMPTS = 3
SOCKET_TIMEOUT = 30
MAX_TRANSFER_SECONDS = 180


class IncompleteTransfer(OSError):
    pass


def transient(error):
    if isinstance(error, urllib.error.HTTPError):
        return error.code in (408, 429, 500, 502, 503, 504)
    if isinstance(error, urllib.error.URLError):
        error = error.reason
    if isinstance(error, ssl.SSLCertVerificationError):
        return False
    if isinstance(error, socket.gaierror):
        return error.errno == socket.EAI_AGAIN
    return isinstance(error, (TimeoutError, socket.timeout, ConnectionError,
                              http.client.IncompleteRead, http.client.RemoteDisconnected,
                              ssl.SSLEOFError, IncompleteTransfer))


def copy_verified(src, dest, spec):
    with tempfile.TemporaryDirectory(dir=dest.parent) as tmp:
        stage = Path(tmp) / dest.name
        shutil.copyfile(src, stage)
        if not valid(stage, spec):
            raise ValueError("Повреждённая копия " + dest.name)
        stage.replace(dest)


def acquire(url, dest, spec, opener, sleep):
    for attempt in range(1, ATTEMPTS + 1):
        print(f"Runtime: {dest.name} — скачивание {attempt}/{ATTEMPTS}", flush=True)
        try:
            with tempfile.TemporaryDirectory(dir=dest.parent) as tmp:
                stage = Path(tmp) / dest.name
                deadline = time.monotonic() + MAX_TRANSFER_SECONDS
                with opener(url, timeout=SOCKET_TIMEOUT) as response, stage.open("xb") as file:
                    left = spec["size"]
                    while left:
                        if time.monotonic() >= deadline:
                            raise TimeoutError("Превышено время передачи")
                        data = response.read(min(left, 1024 * 1024))
                        if not data:
                            raise IncompleteTransfer("Неполный файл " + dest.name)
                        file.write(data)
                        left -= len(data)
                    if time.monotonic() >= deadline:
                        raise TimeoutError("Превышено время передачи")
                    if response.read(1):
                        raise ValueError("Превышен размер " + dest.name)
                if not valid(stage, spec):
                    raise ValueError("Неверная SHA-256 " + dest.name)
                stage.replace(dest)
            return
        except (urllib.error.URLError, OSError, http.client.HTTPException) as error:
            if isinstance(error, urllib.error.HTTPError):
                error.close()
            if not transient(error) or attempt == ATTEMPTS:
                raise RuntimeError(f"Runtime: {dest.name} — загрузка не удалась "
                                   f"({attempt}/{ATTEMPTS}): {error}; проверенные файлы сохранены") from error
            delay = 2 ** (attempt - 1)
            print(f"Runtime: {dest.name} — временная ошибка {error}; повтор через {delay} с", flush=True)
            sleep(delay)


def materialize(pin, root, offline=False, opener=urllib.request.urlopen, sleep=time.sleep):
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
    binaries = workspace / "apps/desktop/src-tauri/binaries"
    for name in FILES:
        spec = pin["assets"][name]
        src, dest = cache / name, output / name
        if not valid(src, spec):
            # The existing candidate and Tauri staging area are read-only
            # sources, never trusted based on name alone.
            staged_name = ("drm-stdio-local-worker-x86_64-pc-windows-msvc.exe"
                           if name == FILES[0] else name)
            staged = binaries / staged_name
            if valid(dest, spec):
                copy_verified(dest, src, spec)
                print(f"Runtime: {name} — кэш восстановлен из candidate", flush=True)
            elif (staged.resolve().is_relative_to(workspace)
                  and valid(staged, spec)):
                copy_verified(staged, src, spec)
                print(f"Runtime: {name} — кэш восстановлен из binaries", flush=True)
            elif offline:
                raise ValueError("Повреждение или отсутствие кэша " + name)
            else:
                url = f'https://github.com/{pin["repository"]}/releases/download/{TAG}/{name}'
                acquire(url, src, spec, opener, sleep)
        if not valid(dest, spec):
            copy_verified(src, dest, spec)
        print(f"Studio {TAG} {name} sha256={spec['sha256']}", flush=True)


if __name__ == "__main__":
    pin = json.loads(Path(__file__).with_name("studio-stable-038.json").read_text("utf-8"))
    materialize(pin, Path("target/dbm-stable-038"), os.getenv("DBM_OFFLINE") == "1")
