"""Materialize only the requested frozen 745 component; never compile shaders."""
import hashlib
import json
from pathlib import Path
import tempfile
import urllib.request
import shutil

RUNTIME = ["drm-stdio-local-worker.exe","ggml-base.dll","ggml-cpu.dll","ggml-vulkan.dll","ggml.dll","llama-common.dll","llama.dll"]
SHADER = ["drm-shaders.pack"]
PIN_SHA = "ebb1389c9bae9424e8907a6a2926a53ac4cc0766"

def valid(path, entry):
    return (path.is_file() and not path.is_symlink()
            and path.stat().st_size == entry["size"]
            and hashlib.sha256(path.read_bytes()).hexdigest() == entry["sha256"])

def materialize(pin_path, cache, output, component, opener=urllib.request.urlopen):
    pin = json.loads(pin_path.read_text(encoding="utf-8"))
    if (pin["repository"], pin["tag"], pin["sourceSha"]) != (
            "dreamkinRU/drmLLMstudio", "preview-modular-v0.1.20-745", PIN_SHA):
        raise ValueError("Frozen runtime identity mismatch")
    names = {"runtime": RUNTIME, "shader": SHADER}[component]
    if sum(pin["assets"][n]["size"] for n in RUNTIME + SHADER) > 49901568:
        raise ValueError("Frozen runtime exceeds budget")
    for folder in (cache, output):
        folder.mkdir(parents=True, exist_ok=True)
        if folder.is_symlink() or not folder.is_dir():
            raise ValueError("Invalid component directory")
    for name in names:
        entry = pin["assets"][name]
        source, target = cache / name, output / name
        if not valid(source, entry):
            with tempfile.TemporaryDirectory(dir=cache) as tmp:
                candidate = Path(tmp) / name
                url = f'https://github.com/{pin["repository"]}/releases/download/{pin["tag"]}/{name}'
                with opener(url, timeout=60) as response, candidate.open("wb") as stream:
                    remaining = entry["size"]
                    while remaining:
                        chunk = response.read(min(65536, remaining))
                        if not chunk:
                            raise ValueError(f"Truncated asset: {name}")
                        stream.write(chunk)
                        remaining -= len(chunk)
                    if response.read(1):
                        raise ValueError(f"Oversized asset: {name}")
                if not valid(candidate, entry):
                    raise ValueError(f"Invalid digest: {name}")
                candidate.replace(source)
        if not valid(target, entry):
            with tempfile.TemporaryDirectory(dir=output) as tmp:
                stage = Path(tmp) / name
                shutil.copyfile(source, stage)
                if not valid(stage, entry):
                    raise ValueError(f"Invalid copied asset: {name}")
                stage.replace(target)
        print(f"Frozen {component}: {name} sha256={entry['sha256']}")
