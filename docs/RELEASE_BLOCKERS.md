# Блокеры перед слиянием и релизом

## Текущая доказательная база

Актуальный HEAD и результат проверки текущего HEAD публикуются в описании PR #1. На каждом кодовом HEAD автоматически выполняется полный `fast` (25/25 тестов, включая 8 end-to-end инъекций отказов и 5 тестов `doctor`, Node 20 warnings — 0) и по label `product-acceptance` — полный `Studio production acceptance` (реальная сборка Studio через GUI, G1–G5, публикация ZIP); конкретные зелёные runs перечислены в PR #1. Дополнительно в каждом `fast` публикуется артефакт `doctor-report` — фактический отчёт `doctor` по инструментам runner'а. Actions выполняются на Node.js 24 без Node 20 warnings.

На реальной машине владельца найдены и исправлены три дефекта движка: потеря не-UTF-8 (CP1251) строк вывода компилятора в журнале, нечтение diagnostic-файлов cargo в новом layout `build/<pkg>/<hash>/` и превышение MAX_PATH из-за длинных имён worktree (имена укорочены 32→13 символов). Root cause падения сборки `drmllmstudio` на машине владельца — длина пути (cl.exe C1083), а не исходники: тот же pin зелёно собирается в CI.

Обе конфигурации профилей проходят локальную проверку `Draft202012Validator` и Windows contract test. Эти результаты не заменяют реальную пользовательскую Windows или полный production-прогон.

## Обязательно решить перед слиянием в `main`

### 1. Не выполнена приёмка на реальной Windows

Собственный критерий релиза требует Portable и Installer на реальной Windows 10, затем регрессию на Windows 11. Чистая пользовательская Windows 10 не проверялась. CI на Windows Server не заменяет это требование.

На машине владельца первая попытка сборки профиля `drmllmstudio` упала на шаге 7 (`llama-cpp-sys-2`, exit 101). Журнал не показал текст ошибки: движок терял строки вывода с невалидным UTF-8 (русские сообщения компилятора в CP1251) — исправлено в этом коммите (lossy-чтение с CP1251-fallback во всех читателях вывода процесса, ослаблен фильтр поиска diagnostic-файлов). Root cause сбоя уточняется по сырым `stderr`/`output` файлам cargo в `.dbm-vk\release\build` на машине владельца; тот же pin Studio зелёно собирается в CI (production run 50493563626), поэтому подозревается локальный toolchain (VS 18 Insiders / portable cmake 4.1 / вручную добавленный Vulkan SDK).

### 2. Производственный прогон выполняется на каждом кодовом HEAD

Полный `Studio production acceptance` запускается через label `product-acceptance` на PR #1 (ручной `workflow_dispatch` с `403` больше не нужен). Зелёные прогоны для HEAD `1998505`, `daa00d7` и `9e78f5e` опубликованы в PR #1 (runs 50488605061, 50492305986, 50493563626): реальная сборка и запуск Studio через GUI, пять gates G1–G5, публикация accepted Portable ZIP. Gate закрыт для текущего HEAD; при следующих кодовых коммитах прогон повторяется тем же механизмом.

### 3. Канал self-update нужно переключить на `main`

`profiles/drmbuildmanager/profile.json` использует `refs/remotes/origin/feat/mvp-foundation-20261215`, чтобы candidate можно было обновлять до слияния. Перед слиянием нужно изменить `sourceRef` на `refs/remotes/origin/main`, дождаться появления builder в `main` и проверить one-click self-update и self-build. Иначе кнопка продолжит вести на старую candidate-ветку. Отдельная кнопка **«Обновить приложение»** обновляет сам EXE и профили напрямую из единого rolling release `latest` по SHA-256, без ZIP; она не заменяет описанное ниже Git-обновление исходников и публикуется только после production gates.

## Обязательно решить перед публичным релизом

### 4. Подготовка чистой машины: doctor реализован и проверен, чистая машина открыта

Команда `doctor` реализована в Tauri-кандидате (`portable-next/src/main.rs`, `run_doctor` + tauri-command `doctor`): read-only проверка Git, Rust (rustc/cargo), Node/npm, Python, CMake, Ninja, NSIS (makensis), MSVC (vswhere + cl.exe), Windows SDK, WebView2 Runtime (реестр), libclang и Vulkan SDK; для каждого инструмента сообщаются статус `OK`/`MISSING`, версия и путь, ничего не устанавливается и не создаётся. Покрыта e2e-тестами `doctor_*` в `fast`: все инструменты присутствуют в отчёте; git/rustc/cargo/python/node находятся на CI с версиями; отсутствующий инструмент деградирует в `MISSING` без паники; запуск не создаёт файлов в каталоге конфигурации. Точный список требований — этот перечень.

Остаётся открыть: фактическая проверка на чистой Windows 10 (gate #1; на машине владельца повторная попытка с обновлённым EXE после фиксов пути и журнала), проверенный portable-набор инструментов (автоматическая компактная загрузка Vulkan SDK по-прежнему недоступна, `prepare_vulkan_sdk`), полноценная подготовка Node/Python. Проводка `toolVersionsStatus` в per-run manifest **не планируется по дизайну**: поле остаётся `NOT RUN`, чтобы manifest не завышал приёмку (guard `tests/native/capture-window.ps1`); фактическое evidence `doctor` — тесты `doctor_*` и артефакт `doctor-report` в каждом `fast`.

### 5. NSIS-приёмка снята решением владельца (portable-only)

Владелец решил: релиз **portable-only**, NSIS-установщик в candidate не входит, изолированная NSIS-приёмка не требуется. Исторический `tools/packaging/drmbuildmanager.nsi` и harness `tests/packaging/nsis_acceptance.ps1` остаются в историческом контуре.

### 6. Матрица внедрения ошибок: движок покрыт end-to-end, GUI-уровень открыт

В candidate добавлены проверки stale `expectedSha`, отмены confirmation без изменения SHA/workspace/profile и tampering профиля/ZIP hash в release manifest. Их результат для текущего HEAD публикуется в PR #1.

End-to-end инъекции отказов через реальный `run_profile` (настоящие процессы, журнал и manifest на диске) добавлены в `portable-next/src/main.rs` (`mod failure_injection_tests`, выполняются в `fast` через `cargo test`): контрольный `PASS`; ошибка компилятора (rustc, exit 1); отклонение команды вне allowlist; отсутствующий скрипт инструмента (python, exit 2); обрыв сети (connection refused, traceback в журнале); ошибка ввода-вывода (mkdir поверх существующего файла); tampering профиля во время сборки (повторная сверка SHA-256 отклоняет ран); отмена выполнения (`CANCELLED`, дерево процессов завершается). Для каждого случая проверяются статус `FAIL`/`CANCELLED` в manifest, сохранённый журнал с диагностикой и отсутствие ложного `SUCCESS`; контрольный прогон доказывает, что harness способен выдать `PASS`. Для оркестрации из тестов добавлены `DBM_CONFIG_DIR`-override в `config_file` и emit-синг `run_profile_with_notify`; GUI-путь `run_profile` не изменён.

Остаётся открыть: инъекции на уровне GUI/WebView-сценариев, буквальная нехватка диска, реальный обрыв сети во время загрузки инструментов и прерывание упаковки NSIS на физических этапах.

### 7. Подписание и полный состав поставки не подтверждены

В candidate добавлены `stage-portable.ps1` и `verify-release-manifest.ps1`: Portable manifest связывает EXE, оба профиля, ZIP hashes и размеры, а contract test проверяет отклонение tampering. Текущий статус честно записан как `UNSIGNED` и `NOT RUN`; результат для текущего HEAD публикуется в PR #1.

Per-run manifest сборки реализован и проверен в Windows GUI-сценариях; он не заменяет release manifest. Остаются фактическое подписание или явный релиз без подписи, проверка SmartScreen и полный manifest инструментов/SDK/зависимостей. Метрика 20 000 000 байт по-прежнему покрывает только EXE и `profiles/`, а не полную release-поставку.

## Закрытые решения и подтверждённые пункты

- Scope ограничен двумя проектами: **drmBuildManager и drmLLMstudio**.
- Внешний PR #193 и GitHub API удалены из builder; источники версий задаются локальными профилями.
- Владелец зафиксировал **Rust/Tauri** как текущую архитектуру. .NET CLI, legacy NSIS-script и CLI contract v1 переведены в исторический контур; см. `docs/ARCHITECTURE.md`, `docs/ENGINE_CONTRACT.md`, `src/drmbuildmanager/README.md` и `tools/packaging/BUILD.md`.
- Tracking синхронизирован в `docs/WORK_PACKAGES.md`: deliverable issues #2–#4 выполнены, issue #5 остаётся open, экспериментальные PR #11–#13 отложены без merge. Закрытие deliverable не закрывает продуктовые gates выше.
- Studio остаётся на точном `sourceSha`; прежние 13 schema-ошибок устранены без ослабления проверок.
- One-click update проверен в clean/dirty WebView-сценариях: одно подтверждение, no-op без повторного checkout, сохранность dirty-работы и повторная проверка профиля.
- Suspended spawn, Job Object и завершение дочерних процессов прошли нативные тесты.
- Per-run manifest записывает источник, профиль, шаги, exit codes, длительности, артефакты и `PASS`/`FAIL`/`CANCELLED`; Windows GUI evidence независимо сверяет SHA и не повышает `NOT RUN` gates.
- Детерминированные контракты отклоняют изменённый EXE builder и отсутствующий нативный launch; внешний API в приёмке не используется.
- Actions переведены с Node.js 20 на Node.js 24: `actions/checkout@v5`, `actions/cache@v5`, `actions/upload-artifact@v6`, `actions/download-artifact@v7`, `actions/github-script@v8`, `mozilla-actions/sccache-action@v0.0.11`; `Swatinem/rust-cache@v2` уже использовал Node.js 24. Breaking changes и inputs сверены перед обновлением. В `fast 50479917256` все updated actions прошли и Node 20 warnings отсутствуют; отдельный production-прогон обновлённого workflow остаётся открытым gate #2.
