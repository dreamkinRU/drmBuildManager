"""Одна локальная сессия DEV. Ctrl+C останавливает получение и просмотр."""

import argparse
from pathlib import Path
import re
import shutil
import subprocess
import sys
import threading
import webbrowser

from live_source import Blocked, Session, require


def viewer(session, studio_root):
    root = Path(__file__).resolve().parents[2] if studio_root is None else studio_root.resolve()
    require(root != session.root and session.root not in root.parents and root not in session.root.parents,
            "Сессия и доверенная копия должны быть в разных папках")
    script = (root / ("tools/dev/builder_ui.mjs" if studio_root is None
                      else "apps/desktop/dev/live.mjs")).resolve()
    require(root in script.parents and script.is_file(), f"Нет доверенного сценария {script}")
    if studio_root is not None:
        require((root / "apps/desktop/node_modules/esbuild/package.json").is_file(),
                "Подготовьте зависимости в доверенной копии Studio по docs/DEV_LIVE.md")
    node = shutil.which("node")
    require(node, "Node.js не найден в PATH")
    return [str(Path(node).resolve()), str(script), "--session", str(session.root)]


def forward(lines, open_tab):
    for line in lines:
        print(line.rstrip(), flush=True)
        if open_tab:
            match = re.search(r"(?:^| )(http://127[.]0[.]0[.]1:[0-9]{1,5}/(?:[a-f0-9]{32}/)?)$", line.strip())
            if match:
                open_tab = False
                try:
                    webbrowser.open_new_tab(match[1])
                except (OSError, webbrowser.Error):
                    print("Откройте указанный адрес в браузере.", file=sys.stderr)


def run(session, command, open_tab):
    sha = session.refresh()
    print(session.project, session.branch, sha, flush=True)
    with subprocess.Popen(command, stdout=subprocess.PIPE, stdin=subprocess.DEVNULL,
                          text=True, encoding="utf-8", errors="replace") as app:
        output = threading.Thread(target=forward, args=(app.stdout, open_tab), daemon=True)
        output.start()
        try:
            while app.poll() is None:
                try:
                    app.wait(timeout=8)
                except subprocess.TimeoutExpired:
                    latest = session.refresh()
                    if latest != sha:
                        sha = latest
                        print(session.project, session.branch, sha, flush=True)
            return app.returncode
        finally:
            if app.poll() is None:
                app.terminate()
                try:
                    app.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    app.kill()
            output.join(timeout=2)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--session", required=True, type=Path)
    parser.add_argument("--studio", type=Path, help="Доверенная копия Studio. Без параметра показывается Builder")
    parser.add_argument("--branch", default="develop")
    parser.add_argument("--no-browser", action="store_true")
    args = parser.parse_args()
    try:
        project = "drmLLMstudio" if args.studio is not None else "drmBuildManager"
        session = Session(args.session, project, args.branch)
        return run(session, viewer(session, args.studio), not args.no_browser)
    except KeyboardInterrupt:
        return 0
    except (Blocked, OSError, subprocess.SubprocessError, ValueError, KeyError, TypeError) as exc:
        print(f"DEV остановлен. {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
