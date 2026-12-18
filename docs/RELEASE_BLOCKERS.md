# Блокеры перед слиянием и релизом

## Текущая доказательная база

Актуальный HEAD и результат проверки текущего HEAD публикуются в описании PR #1. Базовый [Windows fast 50369922916](https://github.com/dreamkinRU/drmBuildManager/actions/runs/50369922916) для `8ddbd6820fce7cfe542d74e54cbcf67d1f46e073` завершился `SUCCESS`: release compile, native/Rust tests, deterministic G1–G5, schema contract, clean/dirty one-click update и реальные WebView-сценарии.

Обе конфигурации профилей проходят локальную проверку `Draft202012Validator` и Windows contract test. Эти результаты не заменяют реальную пользовательскую Windows или полный production-прогон.

## Обязательно решить перед слиянием в `main`

### 1. Не выполнена приёмка на реальной Windows

Собственный критерий релиза требует Portable и Installer на реальной Windows 10, затем регрессию на Windows 11. Чистая пользовательская Windows 10 не проверялась. CI на Windows Server не заменяет это требование.

### 2. Для текущего HEAD отсутствует полный производственный прогон

Полный `Studio production acceptance` после изменения детерминированной приёмки не запускался. Ручной `workflow_dispatch` ранее был отклонён GitHub с `HTTP 403: Resource not accessible by integration`; отказ не обходился. Поэтому сквозно не проверены G5 на реальной сборке Studio, итоговый manifest и запасное получение точного SHA в `tests/native/prepare-studio.ps1`.

### 3. Канал self-update нужно переключить на `main`

`profiles/drmbuildmanager/profile.json` использует `refs/remotes/origin/feat/mvp-foundation-20261215`, чтобы candidate можно было обновлять до слияния. Перед слиянием нужно изменить `sourceRef` на `refs/remotes/origin/main`, дождаться появления builder в `main` и проверить one-click self-update и self-build. Иначе кнопка продолжит вести на старую candidate-ветку.

## Обязательно решить перед публичным релизом

### 4. Подготовка чистой машины неполная

На чистой Windows 10 нужно проверить Git, MSVC/Windows SDK, WebView2, Rust, Node/npm, Python, CMake, Ninja, libclang, NSIS и Vulkan SDK. Автоматическая компактная загрузка Vulkan SDK явно недоступна (`portable-next/src/main.rs`, `prepare_vulkan_sdk`), а полноценная подготовка Node/Python не доказана. Нужен проверенный portable-набор инструментов либо точный список требований и фактически проверенный `doctor`; текущий Tauri-кандидат не заявляет исторический CLI `doctor` как реализованный.

### 5. Не выполнена изолированная приёмка NSIS

Нужны установка в чистый каталог, запуск, smoke-тест, удаление и доказательство сохранности моделей/конфигурации пользователя. `tests/packaging/harness-contract-tests.ps1` проверяет только dry-run и негативные контракты; установщик он не запускает.

### 6. Матрица внедрения ошибок неполная

В candidate добавлены проверки stale `expectedSha`, отмены confirmation без изменения SHA/workspace/profile и tampering профиля/ZIP hash в release manifest. Их результат для текущего HEAD публикуется в PR #1; это не закрывает всю матрицу.

Остаётся фактически доказать отсутствующий инструмент, обрыв сети, ошибку компилятора, нехватку диска, повреждённый кэш и прерванную упаковку на разных этапах. Для каждого случая требуются `FAILED`/`CANCELLED`, полезная диагностика, сохранённый журнал и отсутствие ложного `SUCCESS`.

### 7. Подписание и полный состав поставки не подтверждены

В candidate добавлены `stage-portable.ps1` и `verify-release-manifest.ps1`: Portable manifest связывает EXE, оба профиля, ZIP hashes и размеры, а contract test проверяет отклонение tampering. Текущий статус честно записан как `UNSIGNED` и `NOT RUN`; результат для текущего HEAD публикуется в PR #1.

Остаются фактическое подписание или явный релиз без подписи, проверка SmartScreen, per-run manifest сборки и полный manifest инструментов/SDK/зависимостей. Метрика 20 000 000 байт по-прежнему покрывает только EXE и `profiles/`, а не полную release-поставку.

### 8. Предупреждения CI Actions требуют обновления

Прогон Windows сообщает об устаревшем Node.js 20 у `actions/checkout@v4`, `actions/cache@v4`, `actions/upload-artifact@v4` и других actions. При проверке новых releases GitHub API дважды вернул `rate limit` для `actions/cache` (включая единственный разрешённый retry), поэтому major-обновления не выполнялись вслепую. Нужно сверить breaking changes поддерживаемых версий и повторить проверки.

## Закрытые решения и подтверждённые пункты

- Scope ограничен двумя проектами: **drmBuildManager и drmLLMstudio**.
- Внешний PR #193 и GitHub API удалены из builder; источники версий задаются локальными профилями.
- Владелец зафиксировал **Rust/Tauri** как текущую архитектуру. .NET CLI, legacy NSIS-script и CLI contract v1 переведены в исторический контур; см. `docs/ARCHITECTURE.md`, `docs/ENGINE_CONTRACT.md`, `src/drmbuildmanager/README.md` и `tools/packaging/BUILD.md`.
- Tracking синхронизирован в `docs/WORK_PACKAGES.md`: deliverable issues #2–#4 выполнены, issue #5 остаётся open, экспериментальные PR #11–#13 отложены без merge. Закрытие deliverable не закрывает продуктовые gates выше.
- Studio остаётся на точном `sourceSha`; прежние 13 schema-ошибок устранены без ослабления проверок.
- One-click update проверен в clean/dirty WebView-сценариях: одно подтверждение, no-op без повторного checkout, сохранность dirty-работы и повторная проверка профиля.
- Suspended spawn, Job Object и завершение дочерних процессов прошли нативные тесты.
- Детерминированные контракты отклоняют изменённый EXE builder и отсутствующий нативный launch; внешний API в приёмке не используется.
