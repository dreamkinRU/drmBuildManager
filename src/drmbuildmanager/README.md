# Legacy .NET CLI — исторический контур

Текущая архитектура PR #1 — **Rust/Tauri** в `portable-next`. Этот каталог сохранён как история первоначальной реализации и **не является текущим путем сборки, обновления или приёмки**.

Исторический фрагмент на .NET 10 предоставлял только read-only команды `doctor --json`, `projects --json` и `plan --project ID --ref <40-hex-sha> --mode portable|installer --json`. Он не выполнял update, build, package или launch.

Legacy parser не поддерживает актуальные `repository`, `sourceRef`, `prerequisites` и статусы текущего профиля. Старые примеры с SHA `54a8246e…` удалены из действующей инструкции, чтобы их не принимали за текущий pin Studio.

Актуальные документы:

- [Текущая архитектура](../../docs/ARCHITECTURE.md);
- [Portable Rust/Tauri](../../portable-next/README.md);
- [Актуальные рабочие пакеты](../../docs/WORK_PACKAGES.md).
