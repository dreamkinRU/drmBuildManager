# Legacy .NET/NSIS packaging — исторический контур

`drmbuildmanager.nsi` и прежняя инструкция относились к автономному .NET 10 CLI `DrmBuildManager*.exe` и старому профилю Studio. Владелец зафиксировал **Rust/Tauri** как текущую архитектуру PR #1, поэтому этот packaging-сценарий **не является текущим путем поставки** и не должен использоваться для приёмки текущего candidate.

Текущий Portable candidate собирается из `portable-next` и содержит `drmbuildmanager.exe` плюс профили обоих поддерживаемых проектов. Актуальная инструкция находится в `portable-next/README.md`.

Набор `tests/packaging/nsis_acceptance.ps1` сохранён как отдельный harness для проверки переданного NSIS-установщика. По умолчанию он выполняет только dry-run с `NOT RUN`; фактические install/smoke/uninstall в одноразовой Windows VM ещё не выполнены.

См. [текущую архитектуру](../../docs/ARCHITECTURE.md), [рабочие пакеты](../../docs/WORK_PACKAGES.md) и [блокеры релиза](../../docs/RELEASE_BLOCKERS.md).
