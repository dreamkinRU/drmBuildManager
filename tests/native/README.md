# Windows native acceptance

Эти проверки предназначены **только для Windows 10/11 x64**. В CI они запускаются на `windows-latest`; результат Linux не считается доказательством работоспособности Windows-сборщика.

## Основные проверки

```powershell
cargo test --release --locked --manifest-path portable-next/Cargo.toml -- --nocapture
./tests/native/acceptance-contract-tests.ps1
```

Полный GUI-прогон выполняет `.github/workflows/portable-next.yml`: он собирает Portable EXE, подготавливает source-pinned Git fixtures и последовательно запускает clean, confirmed update и dirty-worktree сценарии через `prepare-*.ps1` и `capture-window.ps1`.

## One Click Update — разделение Fast и релизной проверки

Fast не зависит от того, какие версии сейчас находятся в публичных каналах `latest` и `preview`. Он проверяет native resolver (Cargo tests), контракт updater/helper, фактическую логику UI на синтетических манифестах и изоляцию окружения тестовых процессов. Дополнительная компиляция исторического клиента больше не выполняется.

Реальное обнаружение нового Preview из актуального Stable (`previewUpdates=false`) проверяется **в уже существующем релизном шаге** `Actual Stable to Preview network update in WebView2` в `studio-production.yml`. Используются реальные EXE и SHA-256-проверенные манифесты каналов; версии извлекаются из них. Проверяются явная отмена без изменений, явное согласие, сохранённый выбор канала, корректный перезапуск, сохранение данных и повторная проверка. Успешный Fast сам по себе не заявляет PASS сетевого обновления. Сценарий выполняется только при проверке/доставке нового Preview по разрешению владельца; уже принятый Stable не изменяется.

Оба native update harness создают собственный временный каталог и исключают унаследованные `DBM_*` (включая GUI autorun и recovery). Только намеренные параметры конкретного сценария добавляются заново.

## Per-run manifest

После прохождения предварительной проверки источника каждый запуск профиля создаёт рядом с EXE:

- `logs/build-<runId>.log` — потоковый журнал;
- `logs/build-<runId>.manifest.json` — машиночитаемый итог со статусом `PASS`, `FAIL` или `CANCELLED`.

Manifest содержит origin/branch/SHA/dirty источника, SHA-256 профиля, operation/executable/args/cwd/status/exitCode/durationMs для каждого шага, пути/размеры/SHA-256 артефактов, путь к журналу и ошибку. Незапущенные шаги получают `NOT RUN`. SHA-256 вычисляется потоково через .NET из Windows PowerShell, без зависимости от модуля `Get-FileHash` и без загрузки больших файлов целиком в память.

`PASS` записывается только после повторной проверки результатов, хеширования артефактов и подтверждения неизменности профиля. Ошибка записи журнала или manifest делает запуск ошибочным. Поля `toolVersionsStatus` и `productAcceptance` остаются `NOT RUN` **по дизайну**: per-run manifest не должен сам себе присваивать приёмку (это проверяет guard в `capture-window.ps1`). Фактическое evidence `doctor` публикуется отдельно — тестами `doctor_*` и артефактом `doctor-report` в каждом `fast`, продуктовая приёмка — прогонами `Studio production acceptance`.

`capture-window.ps1` независимо сверяет последний manifest с GUI evidence, повторно вычисляет SHA-256 профиля и артефактов и отклоняет ложный `PASS`.

## Evidence и ограничения

Artifact `native-regression-evidence` содержит GUI JSON/PNG, журналы и per-run manifest. Unit tests проверяют derivation статусов `PASS`/`FAIL`/`CANCELLED`, но не заменяют полную failure-injection матрицу. Windows Server CI не заменяет чистую пользовательскую Windows 10/11, production Studio, изолированный NSIS install/smoke/uninstall и физический Vulkan/GGUF acceptance.
