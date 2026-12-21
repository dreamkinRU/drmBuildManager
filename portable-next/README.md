# drmBuildManager Portable · v0.1.4 Preview

Windows 10 x64, Rust/Tauri. Сохраните рядом с drmbuildmanager.exe каталог
profiles/ с профилями обоих проектов. В настройках выбираются Fast / Production,
Preview-канал (opt-in), тема, CMake jobs 1/2/4 и папка для быстрого открытия
(не меняет фактический путь outputs).

- «Обновить версию» переключает Git checkout на профиль; dirty checkout
  остаётся на месте, для pinned-сборки создаётся отдельный worktree.
- «Собрать и запустить» сначала проверяет SHA, профиль, инструменты и результаты.
- Fast может переиспользовать проверенные component receipts; Production
  выполняет команды и тесты. Cargo/CMake cache не очищается.
- «Запустить» требует успешного манифеста и повторной проверки хешей outputs.
- «Обновить приложение» получает manifest выбранного канала, скачивает только
  несовпадающие EXE/профили, подтверждает fingerprint, проверяет SHA-256.
  При отсутствии acknowledgement GUI helper восстанавливает резервные файлы.
  Настройки, проекты и журналы не входят в payload. Независимая подпись ещё
  не реализована, проверка чистой Windows 10 остаётся открытой.

Инструменты: профиль закрепляет Rust и для Studio Node/Vulkan; Rust, Node,
libclang, CMake и Ninja могут готовиться рядом с приложением. Git, MSVC,
Windows SDK, Python, Vulkan SDK и WebView2 должны быть доступны; ошибки
preflight содержат сведения о недостающей зависимости. Нет загрузки моделей.
Сборка Studio Portable не запускает NSIS.

Опубликованный Preview v0.1.4: https://github.com/dreamkinRU/drmBuildManager/releases/tag/preview
Файлы обновления: EXE, два профиля и update.json. Старый Stable v0.1.2
не тронут. v0.1.3: Настройки → Preview → Сохранить настройки → Обновить
приложение. Network update с реальной кнопкой прошёл в Windows CI #50813478491.
Физическая проверка на Windows 10 остаётся открытой; инструкция —
docs/WINDOWS10_ACCEPTANCE.md. Нет необходимости загружать ZIP для обновления.
