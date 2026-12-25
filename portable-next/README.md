# drmBuildManager Portable · v0.1.18

Windows 10 x64, Rust/Tauri. Актуальные каналы: [Stable](https://github.com/dreamkinRU/drmBuildManager/releases/latest) и [Preview](https://github.com/dreamkinRU/drmBuildManager/releases/tag/preview). Сохраните рядом с drmbuildmanager.exe каталог profiles/ с профилями обоих проектов.

## Работа

Выберите текущий проект и профиль в шапке. «Обновить исходники» обновляет сведения Git и профили. Для закреплённой ревизии используется отдельный worktree при необходимости; dirty checkout сохраняется.

«Собрать и запустить» проверяет ревизию, профиль, инструменты и результаты. Fast переиспользует проверенные component receipts (Smart Skip); Production выполняет команды и тесты. Cargo/CMake cache не очищается. «Запустить» требует успешного манифеста и повторной проверки хешей outputs.

## Обновление приложения

Выберите канал в настройках и используйте кнопку обновления приложения. Манифест определяет изменившиеся файлы; SHA-256 проверяется перед применением. Journaled recovery, резервные файлы и блокировка нескольких экземпляров защищают транзакцию. Настройки, проекты и журналы не входят в payload. Файлы канала: EXE, два профиля и update.json. ZIP для обновления не требуется.

Независимая подпись не реализована (DESCOPE для личного использования); возможны предупреждения SmartScreen. Реальный сетевой rollback инфраструктуры Stable Promotion не проверен.

## Инструменты

Профиль закрепляет Rust и для Studio Node/Vulkan; Rust, Node, libclang, CMake и Ninja могут готовиться рядом с приложением. Git, MSVC, Windows SDK, Python, Vulkan SDK и WebView2 должны быть доступны; диагностика сообщает о недостающих зависимостях. Нет загрузки моделей. Сборка Studio Portable не запускает NSIS.

## Приёмка

Принятый HEAD `d635ced4`, squash merge `7b2011c6`, [PR #43](https://github.com/dreamkinRU/drmBuildManager/pull/43). [Fast](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51780327817), [Production](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51780327875), [Release-only](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51782877258), [Stable Promotion](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51789469016) — PASS.

Физическая Windows 10 принята владельцем. Сетевой переход 0.1.17 → 0.1.18 подтверждён, SHA-256 4/4 между каналами, доставка без пересборки. Подробности: [ROADMAP](../ROADMAP.md), [Release gates](../docs/RELEASE_BLOCKERS.md), [Performance](../docs/PERFORMANCE.md).

Историческая инструкция v0.1.5 сохранена в [Git](https://github.com/dreamkinRU/drmBuildManager/blob/1793345d69acd6451acc95f295581d1ef0b1c283/portable-next/README.md).
