# Профиль сборки drmLLMstudio

## Назначение и источник

Этот профиль предназначен только для репозитория `dreamkinRU/drmLLMstudio` и является одной из двух поддерживаемых целей сборщика наряду с `dreamkinRU/drmBuildManager`.

- **Repository:** `dreamkinRU/drmLLMstudio`.
- **Source SHA:** [`35eaf44441634af0877b64b81b8250d063b704e5`](https://github.com/dreamkinRU/drmLLMstudio/tree/35eaf44441634af0877b64b81b8250d063b704e5).
- **Target:** `x86_64-pc-windows-msvc`.
- **Источник команд:** [desktop-candidate.yml](https://github.com/dreamkinRU/drmLLMstudio/blob/35eaf44441634af0877b64b81b8250d063b704e5/.github/workflows/desktop-candidate.yml) и [environment.json](https://github.com/dreamkinRU/drmLLMstudio/blob/35eaf44441634af0877b64b81b8250d063b704e5/.github/ci/environment.json) для закреплённой ревизии.

Поле `sourceSha` неизменяемое: обновление рабочей копии не меняет профиль и не позволяет незаметно подменить источник при том же ключе кэша. Для другой ревизии нужен отдельно проверенный профиль.

## Предварительные требования

| Требование | Значение из профиля |
|---|---|
| Rust | `1.100.1` |
| Vulkan SDK | `1.4.363.1` |
| Генератор CMake | `Ninja` |
| Файл версии Node | `.github/ci/node-version` |
| SHA-256 SDK | `c02932bd9a968b22d404536108adaacac908c081cd6b0113f5bfefc523dd0a6a` |

Дополнительно требуются Git, npm, Python, MSVC x64/Windows SDK, LLVM/libclang, WebView2 runtime и PowerShell для сценариев приёмки. Фактические версии и доступность на чистой Windows 10 ещё нужно проверить.

## Шаги профиля

| # | Каталог | Команда или операция |
|---|---|---|
| 1 | `apps/desktop/src-tauri` | `cargo +1.100.1 metadata --locked --format-version 1 --no-deps` |
| 2 | `apps/desktop` | `npm ci --prefer-offline` |
| 3 | `apps/desktop` | `npm run build` |
| 4 | `apps/desktop` | `python scripts/make_icon.py` |
| 5 | `apps/desktop/src-tauri` | `cargo +1.100.1 fetch --locked --target x86_64-pc-windows-msvc` |
| 6 | `.` | `cargo +1.100.1 fetch --manifest-path tools/llama-native/Cargo.toml --locked --target x86_64-pc-windows-msvc` |
| 7 | `.` | `cargo +1.100.1 build --manifest-path tools/llama-native/Cargo.toml --release --locked --offline --features local-worker,vulkan --bin drm-stdio-local-worker` |
| 8 | `apps/desktop/src-tauri` | Создать каталог `binaries` |
| 9 | `.` | Скопировать `.dbm-vk/release/drm-stdio-local-worker.exe` в `apps/desktop/src-tauri/binaries/drm-stdio-local-worker-x86_64-pc-windows-msvc.exe` |
| 10 | `apps/desktop/src-tauri` | `cargo +1.100.1 test --release --locked` |
| 11 | `apps/desktop/src-tauri` | `cargo +1.100.1 build --release --locked` |
| 12 | `apps/desktop` | `npm exec --yes --package=@tauri-apps/cli@2.8.4 -- tauri build --bundles nsis` |

Для шага 7 профиль задаёт `LLAMA_BUILD_SHARED_LIBS=0`, `GGML_CCACHE=OFF`, `GGML_NATIVE=OFF`, `CMAKE_BUILD_PARALLEL_LEVEL=1`, `CMAKE_GENERATOR=Ninja`, `CARGO_TARGET_DIR=.dbm-vk` и `LIBCLANG_PATH`.

Статус шагов в JSON — `UPDATED FROM PINNED WORKFLOW; NOT EXECUTED`, состояние `execution` — `NOT RUN`. Эти декларативные поля нельзя принимать за доказательство текущего production-прогона.

## Ожидаемые результаты

| Тип | Путь |
|---|---|
| Desktop | `apps/desktop/src-tauri/target/release/drmLLMstudio.exe` |
| Worker | `apps/desktop/src-tauri/binaries/drm-stdio-local-worker-x86_64-pc-windows-msvc.exe` |
| NSIS | `apps/desktop/src-tauri/target/release/bundle/nsis/*.exe`, ровно один установщик |

## Обновление версии одной кнопкой

В интерфейсе drmBuildManager кнопка **«Обновить версию»** получает точный SHA, показывает текущую и целевую ревизии и после одного подтверждения вызывает безопасное Git-обновление. Для этого профиля цель всегда равна указанному выше `sourceSha`.

- Чистая рабочая копия переключается в detached HEAD без удаления локальной ветки.
- При локальных изменениях создаётся отдельный worktree; исходные файлы и ветка сохраняются.
- После обновления интерфейс заново проверяет совместимость профиля. Сборка запускается отдельной кнопкой или combined update/build.

## Ограничения

Текущий candidate использует нативный Rust-движок. Legacy .NET parser не поддерживает `repository`, `prerequisites`, `sourceRef` и текущий статус шагов; его `BuildEngine` дополнительно требует `VERIFIED` и не является путем выполнения текущего профиля. Полный production-прогон текущего HEAD, чистая Windows 10/11 и изолированная приёмка NSIS остаются отдельными release gates.
