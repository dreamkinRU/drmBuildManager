"""Изолированное получение исходников DEV. Запускается только по явной команде."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import time

PROJECTS = {
    name: f"https://github.com/dreamkinRU/{name}.git"
    for name in ("drmBuildManager", "drmLLMstudio")
}


class Blocked(RuntimeError):
    pass


def require(condition, reason):
    if not condition:
        raise Blocked(reason)


def no_link(path):
    info = path.lstat()
    require(not stat.S_ISLNK(info.st_mode) and not (
        getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT
    ), f"Ссылка или точка повторной обработки: {path}")


def publish(path, data):
    with tempfile.NamedTemporaryFile("w", dir=path.parent, delete=False, encoding="utf-8") as tmp:
        json.dump(data, tmp, ensure_ascii=False)
    try:
        os.replace(tmp.name, path)
    finally:
        Path(tmp.name).unlink(missing_ok=True)


class Session:
    def __init__(self, path, project, branch="develop"):
        require(project in PROJECTS, "Неизвестный проект")
        require(re.fullmatch(r"develop|feature/[A-Za-z0-9][A-Za-z0-9_./-]*", branch),
                "Допустимы только develop и feature/<имя>")
        self.root = Path(os.path.abspath(path))
        self.source = self.root / "source"
        self.marker = self.root / "ready.json"
        self.config = self.source / ".git/config"
        self.project = project
        self.branch = branch
        self.origin = PROJECTS[project]
        self.git_ref_check()
        executable = shutil.which("git")
        require(executable, "Git не найден в PATH")
        self.git_exe = str(Path(executable).resolve())

    def git(self, *args):
        env = {k: v for k, v in os.environ.items() if not k.upper().startswith("GIT_")}
        env.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull,
                   GIT_TERMINAL_PROMPT="0", GIT_NO_REPLACE_OBJECTS="1",
                   GIT_ALLOW_PROTOCOL=self.origin.split(":", 1)[0])
        run = subprocess.run(
            [self.git_exe, "-c", f"core.hooksPath={self.marker.as_posix()}",
             "-c", "core.fsmonitor=false", "-c", "core.protectNTFS=true",
             "-c", "http.followRedirects=false", "-c", "submodule.recurse=false", *args],
            cwd=self.source, env=env, stdin=subprocess.DEVNULL,
            capture_output=True, timeout=120,
        )
        if run.returncode:
            detail = run.stderr.decode("utf-8", "replace").strip()
            raise Blocked(f"git {args[0]} завершился с ошибкой. {detail}")
        return run.stdout.decode("utf-8", "surrogateescape").rstrip("\r\n")

    def initialize(self):
        self.source.mkdir()
        self.git("init", "--template=", "-b", "unborn", ".")
        self.git("remote", "add", "origin", self.origin)
        publish(self.marker, dict(project=self.project, branch=self.branch, sha=None,
                                  state="initializing", origin=self.origin,
                                  configSha256=hashlib.sha256(self.config.read_bytes()).hexdigest()))

    def check_tree(self):
        def fail(error):
            raise error

        for folder, dirs, files in os.walk(self.source, onerror=fail):
            if Path(folder) == self.source and ".git" in dirs:
                dirs.remove(".git")
            for name in dirs + files:
                no_link(Path(folder) / name)

    def check(self, data):
        require((data["project"], data["branch"], data["origin"]) ==
                (self.project, self.branch, self.origin),
                "Для другого проекта или ветки нужна отдельная папка сессии")
        for path in (self.source, self.source / ".git", self.config):
            no_link(path)
        require((self.source / ".git").is_dir(), "Вложенный worktree не поддерживается")
        require(data["sha"] is None or re.fullmatch("[0-9a-f]{40}", data["sha"]),
                "Некорректный SHA сессии")
        require((data["sha"] is None) == (data["state"] == "initializing"),
                "Несогласованные данные сессии")
        self.check_tree()
        require(hashlib.sha256(self.config.read_bytes()).hexdigest() == data["configSha256"],
                "Изменена конфигурация Git сессии")
        require(Path(self.git("rev-parse", "--show-toplevel")).resolve() == self.source and
                self.git("remote", "get-url", "--all", "origin") == self.origin,
                "Подмена каталога или origin")
        if data["sha"] is None:
            require(not self.git("for-each-ref", "--count=1", "refs/heads/"),
                    "Неожиданная локальная ветка")
            require(self.git("symbolic-ref", "HEAD") == "refs/heads/unborn", "Изменён HEAD")
        else:
            require(self.git("rev-parse", "--abbrev-ref", "HEAD") == "HEAD"
                    and self.git("rev-parse", "--verify", "HEAD") == data["sha"],
                    "Локальный HEAD изменён")
        require(not self.git("status", "--porcelain=v1", "-z", "--ignored", "-uall"),
                "Есть локальные изменения или посторонние файлы")
        require(all(not entry or entry.startswith("H ")
                    for entry in self.git("ls-files", "-v", "-z").split("\0")),
                "Обнаружены скрытые от Git изменения индекса")

    def refresh(self):
        require(not (self.root / ".git").exists(), "Создайте сессию вне рабочей копии Git")
        for parent in self.root.parents:
            if parent.exists():
                no_link(parent)
            require(not (parent / ".git").exists(), "Создайте сессию вне рабочей копии Git")
        fresh = not self.root.exists()
        if fresh:
            self.root.mkdir(parents=True)
        no_link(self.root)
        if not fresh:
            require(self.marker.is_file(), "Существующая папка не является сессией DEV")
            no_link(self.marker)
        lock = self.root / "update.lock"
        with lock.open("x"):
            pass
        try:
            if fresh:
                self.initialize()
            data = json.loads(self.marker.read_text(encoding="utf-8"))
            require(data["state"] in ("initializing", "ready"),
                    "Предыдущее переключение прервано. Создайте отдельную сессию")
            self.check(data)
            depth = ["--depth=1"] if data["sha"] is None else []
            self.git("fetch", *depth, "--no-tags", "--no-recurse-submodules", "--refmap=",
                     "origin", "refs/heads/" + self.branch)
            target = self.git("rev-parse", "--verify", "FETCH_HEAD^{commit}")
            require(re.fullmatch("[0-9a-f]{40}", target), "Некорректный SHA")
            if target == data["sha"]:
                return target
            if data["sha"]:
                self.git("merge-base", "--is-ancestor", data["sha"], target)
            entries = self.git("ls-tree", "-r", "-z", target).split("\0")
            require(all(not e or e.startswith(("100644 blob ", "100755 blob ")) for e in entries),
                    "В DEV запрещены символические ссылки и подмодули")
            self.check(data)
            publish(self.marker, dict(data, state="updating"))
            self.git("switch", "--detach", "--no-overwrite-ignore", "--no-recurse-submodules", target)
            data.update(sha=target, state="ready")
            self.check(data)
            publish(self.marker, data)
            return target
        finally:
            lock.unlink()

    def git_ref_check(self):
        require(not any(not part or part.startswith(".") or
                        part.endswith(".lock") for part in self.branch.split("/"))
                and ".." not in self.branch and not self.branch.endswith("."),
                "Недопустимое имя ветки")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--session", required=True, type=Path)
    parser.add_argument("--project", required=True, choices=sorted(PROJECTS))
    parser.add_argument("--branch", default="develop")
    parser.add_argument("--watch", action="store_true", help="Проверять ветку каждые 8 секунд")
    args = parser.parse_args()
    try:
        session = Session(args.session, args.project, args.branch)
        last = None
        while True:
            sha = session.refresh()
            if sha != last:
                print(f"{session.project} {session.branch} {sha} {session.source}", flush=True)
                last = sha
            if not args.watch:
                return 0
            time.sleep(8)
    except KeyboardInterrupt:
        return 0
    except (Blocked, OSError, subprocess.SubprocessError, ValueError, KeyError, TypeError) as exc:
        print(f"DEV остановлен. {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
