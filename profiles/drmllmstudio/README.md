# Профиль сборки drmLLMstudio — DBM-002

> **Исторический снимок.** Ссылки ниже относятся к SHA `54a8246e9f14c7b99a2fcf0c8b59dcca8b240ec1`. В `profile.json` для HEAD кода `3e0a735cb91d25f2643d65044bd27a02b69092bb` указан другой SHA — `35eaf44441634af0877b64b81b8250d063b704e5`. Перед слиянием документ, команды и экземпляр профиля нужно повторно проверить и синхронизировать.

Снимок источника: [54a8246e9f14c7b99a2fcf0c8b59dcca8b240ec1](https://github.com/dreamkinRU/drmLLMstudio/blob/54a8246e9f14c7b99a2fcf0c8b59dcca8b240ec1/../), Windows x64 MSVC. `VERIFIED` тогда означало подтверждение по источнику, а не выполнение WORKER-02. Все состояния выполнения на момент снимка были `NOT RUN`. При изменении SHA источника требуется повторная проверка. Снимок относился только к тогдашнему `main`, а не к незалитым веткам.

## Набор инструментов

[Манифест окружения](https://github.com/dreamkinRU/drmLLMstudio/blob/54a8246e9f14c7b99a2fcf0c8b59dcca8b240ec1/.github/ci/environment.json): Node 22.23.5, Rust для desktop/native 1.100.1, целевая платформа `x86_64-pc-windows-msvc`. Требуются Git, npm, rustup, Cargo, MSVC x64 и Windows SDK, Python, CMake, LLVM/libclang, среда выполнения WebView2 (desktop README) и PowerShell для подготовки и приёмки. Следует записывать фактические версии; минимальные версии и совместимость Windows 10 нельзя выводить предположением. Tauri CLI 2.8.4 указан в workflow на строке 143. Подготовка NSIS на локальном хосте — `NOT VERIFIED`. Требуется инициализированное окружение MSVC.

Окружение native-сборки: `LLAMA_BUILD_SHARED_LIBS=0`, `GGML_CCACHE=OFF`, `GGML_NATIVE=OFF`, `CMAKE_BUILD_PARALLEL_LEVEL=4`, `LIBCLANG_PATH=C:\Program Files\LLVM\bin`. Последний путь относится к CI; локально его нужно разрешить и проверить.

## Упорядоченные команды исторического снимка

| Каталог относительно репозитория | Executable и аргументы | Доказательство |
|---|---|---|
| `apps/desktop/src-tauri` | `cargo +1.100.1 metadata --locked --format-version 1 --no-deps` | [проверено](https://github.com/dreamkinRU/drmLLMstudio/blob/54a8246e9f14c7b99a2fcf0c8b59dcca8b240ec1/.github/workflows/desktop-candidate.yml#L75) |
| `apps/desktop` | `npm ci --prefer-offline` | [проверено](https://github.com/dreamkinRU/drmLLMstudio/blob/54a8246e9f14c7b99a2fcf0c8b59dcca8b240ec1/.github/workflows/desktop-candidate.yml#L81) |
| `apps/desktop` | `npm run build` | [проверено](https://github.com/dreamkinRU/drmLLMstudio/blob/54a8246e9f14c7b99a2fcf0c8b59dcca8b240ec1/.github/workflows/desktop-candidate.yml#L82) |
| `apps/desktop` | `python scripts/make_icon.py` | [проверено](https://github.com/dreamkinRU/drmLLMstudio/blob/54a8246e9f14c7b99a2fcf0c8b59dcca8b240ec1/.github/workflows/desktop-candidate.yml#L83) |
| `apps/desktop/src-tauri` | `cargo +1.100.1 fetch --locked --target x86_64-pc-windows-msvc` | [проверено](https://github.com/dreamkinRU/drmLLMstudio/blob/54a8246e9f14c7b99a2fcf0c8b59dcca8b240ec1/.github/workflows/desktop-candidate.yml#L99) |
| `.` | `cargo +1.100.1 fetch --manifest-path tools/llama-native/Cargo.toml --locked --target x86_64-pc-windows-msvc` | [проверено](https://github.com/dreamkinRU/drmLLMstudio/blob/54a8246e9f14c7b99a2fcf0c8b59dcca8b240ec1/.github/workflows/desktop-candidate.yml#L125) |
| `.` | `cargo +1.100.1 build --manifest-path tools/llama-native/Cargo.toml --release --locked --offline --features local-worker --bin drm-stdio-local-worker` | [проверено](https://github.com/dreamkinRU/drmLLMstudio/blob/54a8246e9f14c7b99a2fcf0c8b59dcca8b240ec1/.github/workflows/desktop-candidate.yml#L126) |
| `apps/desktop/src-tauri` | `cargo +1.100.1 test --release --locked` | [проверено](https://github.com/dreamkinRU/drmLLMstudio/blob/54a8246e9f14c7b99a2fcf0c8b59dcca8b240ec1/.github/workflows/desktop-candidate.yml#L131) |
| `apps/desktop/src-tauri` | `cargo +1.100.1 build --release --locked` | [проверено](https://github.com/dreamkinRU/drmLLMstudio/blob/54a8246e9f14c7b99a2fcf0c8b59dcca8b240ec1/.github/workflows/desktop-candidate.yml#L134) |
| `apps/desktop` | `npm exec --yes --package=@tauri-apps/cli@2.8.4 -- tauri build --bundles nsis` | [проверено](https://github.com/dreamkinRU/drmLLMstudio/blob/54a8246e9f14c7b99a2fcf0c8b59dcca8b240ec1/.github/workflows/desktop-candidate.yml#L143) |

После сборки нативного worker и перед тестами и сборкой desktop нужно создать `apps/desktop/src-tauri/binaries` и скопировать `tools/llama-native/target/release/drm-stdio-local-worker.exe` в `apps/desktop/src-tauri/binaries/drm-stdio-local-worker-x86_64-pc-windows-msvc.exe` ([проверенные строки 127–128](https://github.com/dreamkinRU/drmLLMstudio/blob/54a8246e9f14c7b99a2fcf0c8b59dcca8b240ec1/.github/workflows/desktop-candidate.yml#L127-L128)). Использовать файловые операции, а не shell-конкатенацию. Команды fetch выше непосредственно используют онлайн-запасной вариант workflow; режим offline-first необязателен. Не запускать сборку offline, пока зависимости из lockfile не получены. Frontend-сборка вызывает визуальную проверку, `tsc --noEmit` и `build.mjs` ([package.json](https://github.com/dreamkinRU/drmLLMstudio/blob/54a8246e9f14c7b99a2fcf0c8b59dcca8b240ec1/apps/desktop/package.json#L6-L9)).

## Результаты и приёмка исторического снимка

- Desktop EXE: `apps/desktop/src-tauri/target/release/drmLLMstudio.exe`. Требовалось запустить с аргументом `--self-check` и кодом выхода 0 ([проверено](https://github.com/dreamkinRU/drmLLMstudio/blob/54a8246e9f14c7b99a2fcf0c8b59dcca8b240ec1/.github/workflows/desktop-candidate.yml#L135-L139)). Это не GUI- и не inference-тест.
- Worker: пути выше. Подготовка portable-дистрибутива и полнота среды выполнения — `NOT VERIFIED`; отдельный desktop EXE нельзя выдавать за Portable-продукт. Portable-запуск блокировался до проверки размещения sidecar-файлов и приёмки среды выполнения.
- NSIS: `apps/desktop/src-tauri/target/release/bundle/nsis/*.exe`; ровно один свежий установщик с SHA-256 ([проверено](https://github.com/dreamkinRU/drmLLMstudio/blob/54a8246e9f14c7b99a2fcf0c8b59dcca8b240ec1/.github/workflows/desktop-candidate.yml#L144-L154)). Имя файла не угадывается. Tauri config объявляет `externalBin` и цель NSIS ([источник](https://github.com/dreamkinRU/drmLLMstudio/blob/54a8246e9f14c7b99a2fcf0c8b59dcca8b240ec1/apps/desktop/src-tauri/tauri.conf.json#L26-L36)).
- Workflow приёмки установленной CPU-версии использует изолированный каталог, фиксированные размер и хеш GGUF, установленные desktop и worker, `--product-acceptance`, отчёт модели, код 0 и префикс отчёта `PASS installed_cpu_gguf=1` ([проверено](https://github.com/dreamkinRU/drmLLMstudio/blob/54a8246e9f14c7b99a2fcf0c8b59dcca8b240ec1/.github/workflows/desktop-candidate.yml#L155-L189)). Фактические установка, удаление, сохранность данных, GPU и локальная приёмка Windows 10 на момент снимка были `NOT RUN`. Изолированный набор проверки делегирован DBM-003.
- Vulkan: [workflow](https://github.com/dreamkinRU/drmLLMstudio/blob/54a8246e9f14c7b99a2fcf0c8b59dcca8b240ec1/.github/workflows/vulkan-candidate.yml#L102-L129) проверяет только link-only-пробу `cargo +1.100.1 build --release --locked --offline --features vulkan --example vulkan_probe` в `tools/llama-native` после подготовки закреплённого SDK и MSVC/Ninja. Это не проверенный рецепт Vulkan desktop/NSIS; выполнение на GPU — `NOT RUN`.
- Кэш был отключён в начальном движке; повторное использование скомпилированных результатов между ревизиями запрещено. Нельзя слепо наследовать пути или кэш исполнителя CI. Старый desktop README описывает диагностическую оболочку и устарел относительно workflow; приоритет у workflow.

## Схема

`profile.schema.json` определяет декларативные доказательства команд и результаты, а не исполняемый экземпляр профиля. MASTER должен предоставить экземпляр и проверить его, разрешать пути внутри извлечённой рабочей копии, запрещать shell-строки и отклонять шаги `NOT VERIFIED`. Для npm на Windows требуется доверенная стратегия разрешения launcher (локально `NOT VERIFIED`). Автоматического выполнения из этого документа нет.
