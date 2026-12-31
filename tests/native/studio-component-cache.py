"""Перенос проверенных результатов Studio между Windows runner одного профиля."""
import hashlib
import re
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

TAURI = "apps/desktop/src-tauri/"
ICON = TAURI + "icons/icon.ico"


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def layout(profile):
    if profile == "drmllmstudio-modular-local":
        return "modular-local", "modular-local-v1", {"frontend", "runtime", "shader", "desktop"}
    if profile == "drmllmstudio-stable-037":
        return "stable-037", "stable-037", {"frontend", "stable-runtime", "desktop"}
    if (profile == "drmllmstudio-stable-038" or profile.startswith("drmllmstudio-local-")
            or re.fullmatch(r"drmllmstudio-dev-[0-9a-f]{40}", profile)):
        return "stable-038", "stable-038-v1", {"frontend", "worker", "desktop"}
    raise ValueError(profile)


def safe(root, rel):
    parts = rel.split("/")
    if any(p in ("", ".", "..") or ":" in p or "\\" in p for p in parts):
        raise ValueError(rel)
    path = root.joinpath(*parts)
    if not path.resolve().is_relative_to(root) or path.is_symlink():
        raise ValueError(rel)
    return path


def transfer(src, dst, profile):
    # Никаких Git-файлов, настроек Builder, секретов и готовых отчётов GUI.
    family, graph, components = layout(profile)
    receipt = TAURI + "target/dbm-graph-" + graph + ".json"
    records = json.loads(safe(src, receipt).read_text(encoding="utf-8-sig"))
    if set(records) != components:
        raise ValueError("Incomplete graph")
    candidate = "target/dbm-" + family + "/candidate/"
    paths = {}
    for record in records.values():
        if not record["outputs"]:
            raise ValueError("Empty component")
        for rel, expected in record["outputs"].items():
            if not (rel in (ICON, "apps/desktop/dist", TAURI + "permissions") or
                    rel.startswith(("apps/desktop/dist/", candidate, TAURI + "binaries/", TAURI + "permissions/"))):
                raise ValueError(rel)
            source, dest = safe(src, rel), safe(dst, rel)
            if expected == "directory":
                if not source.is_dir():
                    raise ValueError(rel)
            elif not source.is_file() or digest(source) != expected:
                raise ValueError("SHA-256 mismatch: " + rel)
            if dest.exists() and not (dest.is_dir() if expected == "directory" else
                                      dest.is_file() and digest(dest) == expected):
                raise ValueError("Existing file differs: " + rel)
            paths[rel] = expected
    if candidate + "drmLLMstudio.exe" not in paths:
        raise ValueError("Desktop missing")
    # Сначала проверяем весь набор, затем копируем. Граф записывается последним.
    for rel, expected in paths.items():
        dest = safe(dst, rel)
        if expected == "directory":
            dest.mkdir(exist_ok=True, parents=True)
        elif not dest.exists():
            dest.parent.mkdir(exist_ok=True, parents=True)
            shutil.copyfile(safe(src, rel), dest)
    out = safe(dst, receipt)
    out.parent.mkdir(exist_ok=True, parents=True)
    shutil.copyfile(safe(src, receipt), out)
    return paths[candidate + "drmLLMstudio.exe"]


def main(mode):
    env = os.environ
    root = Path(env["DBM_CI_GUI_WORKSPACE"]).resolve()
    bundle = Path(env["RUNNER_TEMP"]).resolve() / "studio-verified"
    profile = env["DBM_CI_GUI_PROFILE"]
    sha = env["DBM_CI_DESKTOP_SHA"]
    if profile.startswith("drmllmstudio-dev-") and profile != "drmllmstudio-dev-" + sha:
        raise ValueError("Desktop SHA differs from development profile")
    if subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root, text=True).strip() != sha:
        raise ValueError("Unexpected Studio revision")
    subprocess.run(["git", "diff", "--quiet", "HEAD", "--"], cwd=root, check=True)
    meta = bundle / "verified.json"
    if mode == "save":
        bundle.mkdir(exist_ok=True)
        exe = transfer(root, bundle, profile)
        launch = json.loads(Path("builder-output/local-modular-launch.json").read_text(encoding="utf-8-sig"))
        if launch["sha256"] != exe or launch["sourceSha"] != sha or launch["status"] != "PASS":
            raise ValueError("Launch mismatch")
        meta.write_text(json.dumps(dict(profile=profile, sha=sha, exe=exe, run=env["GITHUB_RUN_ID"],
                                         attempt=env["GITHUB_RUN_ATTEMPT"])), encoding="utf-8")
    elif mode == "restore":
        data = json.loads(meta.read_text(encoding="utf-8"))
        if data["profile"] != profile or data["sha"] != sha:
            raise ValueError("Wrong cache identity")
        if transfer(bundle, root, profile) != data["exe"]:
            raise ValueError("Wrong Desktop hash")
        print("Restored verified Desktop", data)
    else:
        raise ValueError(mode)


if __name__ == "__main__":
    main(sys.argv[1])
