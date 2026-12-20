# Рабочие пакеты — актуальный регистр

## Интеграционное решение

Интеграционная ветка: `feat/mvp-foundation-20261215`, PR #1 остаётся Draft. `main` не изменялся.

Владелец зафиксировал **Rust/Tauri** как текущую архитектуру. .NET CLI в `src/drmbuildmanager`, legacy NSIS-script и отдельный CLI-контракт v1 переведены в исторический контур; они сохранены, но не являются текущим путем PR #1.

Актуальный HEAD и результат проверки текущего HEAD публикуются в описании PR #1. Доказательство per-run manifest перед этим tracking-изменением: [Windows fast 50479917256](https://github.com/dreamkinRU/drmBuildManager/actions/runs/50479917256) для code HEAD `554efec98be5ed88763ddd3f4760996e02f9d91f` — `SUCCESS`, 13 Rust tests, три GUI manifest со статусом `PASS` и Actions на Node.js 24 без Node 20 warnings.

## Текущие статусы

| Пакет | Статус deliverable | Доказательство | Что остаётся отдельно |
|---|---|---|---|
| DBM-002 / issue #2 — профиль drmLLMstudio | **Выполнен.** Профиль, схема и русское README синхронизированы; текущий pin — `35eaf44441634af0877b64b81b8250d063b704e5`. | Локально пройдена полная JSON Schema; в `fast 50392975876` пройден Windows contract для обоих профилей. | Production-сборка Studio, реальная Windows и NSIS-приёмка — `NOT RUN`. |
| DBM-003 / issue #3 — NSIS acceptance harness | **Выполнен как harness.** Dry-run, проверка SHA, изолированные пути, smoke/uninstall-контракт и сохранность user-data описаны и реализованы. | `tests/packaging/harness-contract-tests.ps1` добавлен в текущий `fast`; выполняются только dry-run-негативные контракты. | Фактические install/smoke/uninstall в одноразовой Windows VM — `NOT RUN`. |
| DBM-004 / issue #4 — CLI/toolchain specification | **Выполнен как историческая спецификация.** Сравнение runtime и требования к обнаружению инструментов сохранены. | Владельческое решение и фактическая архитектура записаны в `docs/ARCHITECTURE.md`. | Текущий candidate не реализует отдельный CLI v1; не выдавать спецификацию за выполненный `doctor`. |
| DBM-005 / issue #5 — executable engine и source manager | **OPEN, частично реализован в Rust/Tauri.** Update, build, output check, launch, supervisor и per-run manifest существуют. | `fast 50392975876`: 13 tests, clean/confirmed/dirty GUI PASS и три manifest с проверенными source/profile/artifact SHA. | Отдельные CLI `plan`/`history`, failure matrix на уровне GUI, проводка `toolVersionsStatus` из `doctor` и реальная Windows 10/11 acceptance не завершены (команда `doctor` реализована и покрыта тестами; end-to-end инъекции отказов на уровне движка добавлены в `mod failure_injection_tests`). |
| Эксперименты PR #11–#13 | **DEFERRED по решению владельца, без merge.** | Это статические browser-прототипы и их собственные capture, не доказательства текущего Tauri UI. | Новое решение требуется только для явного возобновления эксперимента; в PR #1 они не интегрируются. |

Issues **#2–#4 закрыты как Done** со ссылками на evidence. Issue **#5 остаётся open**: per-run manifest добавлен, команда `doctor` реализована и покрыта тестами, end-to-end инъекции отказов на уровне движка добавлены, но проверка `doctor` на чистой машине, failure matrix на уровне GUI и приёмка на реальной Windows не закрыты. PR **#11–#13 остаются открытыми отложенными Draft без merge**. Закрытие deliverable не закрывает продуктовые release gates.

## Историческая справка

- Первоначальный профиль Studio ссылался на SHA `54a8246e…`; этот pin удалён из текущей документации. Текущий источник и команды указаны в `profiles/drmllmstudio/README.md`.
- Исторический .NET CLI CI `#49478541708` доказывал только тогдашний read-only фрагмент на Windows Server. Он не является доказательством текущего Rust/Tauri-кандидата.
- Ранние успешные прогоны, включая `50362278361` и `50364639613`, сохранены как история. Они не заменяют проверку текущего HEAD.
- Worker PR #6 и #7 были источниками исторических пакетов; их старые статусы не определяют текущее состояние PR #1.

## Правила статусов

- `VERIFIED` для источника не означает `EXECUTED` для команды.
- Успех CI не доказывает локальную установку на реальной Windows.
- Успех сборки не доказывает успех Portable, Installer, launch или продуктовой приёмки.
- Dry-run NSIS harness возвращает `NOT RUN`, а не `PASS` установки.
- Приёмка Vulkan desktop/GPU и физическая GGUF-проверка остаются отдельными gates.
- Без явного одобрения пользователя запрещены изменения `main`, слияние и перевод PR из Draft.
