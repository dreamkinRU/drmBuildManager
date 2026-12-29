"""Проверка релизной версии до компиляции и построение ключа кэша Builder."""
import argparse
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


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--target")
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[2] / "portable-next"
    requested = (root / "candidate-version.txt").read_text("ascii").strip()
    if args.target is not None and args.target != requested:
        parser.error("Цель не совпадает с заявкой на выпуск")
    print("Builder", check_version(root, requested))
