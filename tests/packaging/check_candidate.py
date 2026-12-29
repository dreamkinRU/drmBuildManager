"""Проверка релизной версии до компиляции и построение ключа кэша Builder."""
import argparse
import hashlib
import json
import re
import tomllib
from pathlib import Path


def check_version(root, target):
    package = tomllib.loads((root / "Cargo.toml").read_text("utf-8"))["package"]
    lock = tomllib.loads((root / "Cargo.lock").read_text("utf-8"))["package"]
    versions = [item["version"] for item in lock if item["name"] == "drmbuildmanager"]
    config = json.loads((root / "tauri.conf.json").read_text("utf-8-sig"))
    if (not re.fullmatch(r"(?:0|[1-9]\d*)(?:\.(?:0|[1-9]\d*)){2}", target, re.ASCII)
            or package["name"] != "drmbuildmanager" or versions != [target]
            or package["version"] != target or config["version"] != target):
        raise ValueError(f"Цель {target}, Cargo.toml {package['version']}, Cargo.lock {versions}, Tauri {config['version']}")
    return target


def embedded_files(root):
    paths = set()
    for path in [root / "build.rs", *sorted((root / "src").rglob("*.rs"))]:
        for value in re.findall(r'include_(?:bytes|str)!\s*\(\s*"([^"]+)"', path.read_text("utf-8")):
            target = (path.parent / value).resolve(strict=True)
            if not target.is_relative_to(root):
                paths.add(target.relative_to(root.parent).as_posix())
    if not paths:
        raise ValueError("Нет встроенных внешних файлов")
    return sorted(paths)


def embedded_digest(root, paths):
    entries = [(path, hashlib.sha256((root.parent / path).read_bytes()).hexdigest()) for path in paths]
    return hashlib.sha256(json.dumps(entries, separators=(",", ":")).encode()).hexdigest()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--target")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[2] / "portable-next"
    requested = (root / "candidate-version.txt").read_text("ascii").strip()
    if args.target is not None and args.target != requested:
        parser.error("Цель не совпадает с заявкой на выпуск")
    print("Builder", check_version(root, requested))
    paths = embedded_files(root)
    fingerprint = embedded_digest(root, paths)
    print("Embedded inputs", len(paths), fingerprint, paths)
    if args.output:
        with args.output.open("a", encoding="utf-8") as f:
            print("embedded=" + fingerprint, file=f)
