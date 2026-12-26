"""Verify and stage a pinned Studio modular release. No network or compilation."""
import argparse
import hashlib
from pathlib import Path
import shutil
import tempfile

RUNTIME = ("drm-stdio-local-worker.exe", "ggml-base.dll", "ggml-cpu.dll",
           "ggml-vulkan.dll", "ggml.dll", "llama-common.dll", "llama.dll",
           "drm-shaders.pack")
BASE = ("drmLLMstudio.exe", "README.md")
SKIN = ("drmSkinStudio.zip", "drmSkinStudio.zip.sha256")
LIMIT = 49_901_568

def digest(path):
    if path.is_symlink() or not path.is_file() or not path.stat().st_size:
        raise ValueError(f"Invalid asset: {path.name}")
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()

def verify(root, pin, skin_pin):
    manifest = root / "SHA256SUMS.txt"
    if digest(manifest) != pin or manifest.stat().st_size > 1024:
        raise ValueError("Manifest pin or size mismatch")
    expected = set(BASE + RUNTIME)
    seen = set()
    for line in manifest.read_text(encoding="ascii").splitlines():
        checksum, name = line.split()
        if name not in expected or name in seen or digest(root / name) != checksum.lower():
            raise ValueError("Invalid manifest entry")
        seen.add(name)
    if seen != expected:
        raise ValueError("Incomplete manifest")
    if sum((root / n).stat().st_size for n in RUNTIME) > LIMIT:
        raise ValueError("Runtime exceeds legacy size budget")
    checksum, name = (root / SKIN[1]).read_text(encoding="ascii").split()
    if digest(root / SKIN[1]) != skin_pin or name.lstrip("*") != SKIN[0] or digest(root / SKIN[0]) != checksum.lower():
        raise ValueError("Skin checksum mismatch")

def stage(source, output, pin, skin_pin):
    verify(source, pin, skin_pin)
    if output.exists():
        raise FileExistsError(output)
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as temp:
        candidate = Path(temp) / "candidate"
        candidate.mkdir()
        for name in BASE + RUNTIME + SKIN + ("SHA256SUMS.txt",):
            shutil.copyfile(source / name, candidate / name)
        verify(candidate, pin, skin_pin)
        candidate.rename(output)

if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("source", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--manifest-sha256", required=True)
    p.add_argument("--skin-checksum-sha256", required=True)
    a = p.parse_args()
    stage(a.source, a.output, a.manifest_sha256, a.skin_checksum_sha256)
