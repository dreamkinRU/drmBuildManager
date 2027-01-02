# Live DEV Builder и Studio

Встроенный **Live DEV** работает с каноническими репозиториями `dreamkinRU/drmBuildManager` и `dreamkinRU/drmLLMstudio`, ветками `develop` и `feature/*`. Он не изменяет `main`, Stable, Shader Freeze, Release Gate, Runtime/Shader, пользовательские рабочие копии и их кэши. CAS для обновления ветки PR — обычный fast-forward, `force=false`.

Текущий пакет не является полной физической приёмкой Live DEV. Builder frontend и Studio A1 contract v2 реализованы и проверены указанными ниже локальными fixtures. Publication и validated running разделены: native/frontend status fail-closed, а реальный Windows cross-process restart остаётся **NOT_RUN**.

## Запуск и изоляция

1. Выберите проект и ветку `develop` или `feature/*`, затем нажмите **DEV**. Повторная команда останавливает DEV; из нативного Builder DEV доступен **Вернуться к Stable**. Смена ветки создаёт отдельную сессию.
2. Разрешены только точные canonical origins двух проектов. UI использует ту же exact-origin проверку; fork или похожее имя не принимаются.
3. Для origin+branch создаются отдельные bare repository, worktree на SHA, `data`, `logs` и `cache`. Stable EXE/config закрепляются в identity сессии и не копируются в DEV data.
4. Git poll выполняется через 8 секунд после завершения предыдущей операции. Принимаются только fast-forward потомки текущего SHA; rewritten history требует новой сессии без force.
5. Staged, unstaged, untracked и ignored-изменения изолированного worktree останавливают его использование. `reset`, `clean`, `stash` и force не выполняются. Опубликованный Studio `worktrees/<sha>` также проверяется на dirt перед каждым poll.
6. `update.lock` исключает concurrent update активного owner. Stale lock и pending transaction сохраняются для диагностики и recovery, а не удаляются без проверки.

Панель показывает project, phase, source/current SHA, отдельные running и published SHA, дату коммита, версию, classification, cache hit, изменённые пути, recovery и журнал операций.

## Builder: ключ Core из реальных входов

Receipt Core cache имеет `schema_version = 2`. Репозиторный SHA и tree SHA сохранены как `source_sha`/`tree_sha` **только для provenance** и больше не обязательны для cache hit.

Ключ вычисляется из:

- графа Rust-модулей от `src/main.rs` и `build.rs`;
- literal `include_bytes!` / `include_str!`;
- actual `frontendDist`, включая embedded HTML/JS/CSS/runtime, и `bundle.icon`;
- `Cargo.toml`, `Cargo.lock`, `build.rs`, `tauri.conf.json` и Cargo config;
- rustc/cargo version, host/target, OS/architecture и relevant build environment.

Существуют два связанных digest:

- полный `key` — все входы, включая `index.html`, `app.js`, `style.css`;
- `native_key` — те же входы, кроме только этих трёх hot-reloadable файлов. `dev-runtime.js` остаётся native input.

Новые verified entries адресуются по `native_key`, а полный `key` и `source_sha` сохраняют provenance точной сборки. Prepared candidate хранит отдельные `source_sha` и `target_sha`, переживает frontend revisions и `Session::recover`, но перед activation заново проверяет source/target identity и SHA-256. Legacy full-key entries читаются только при точном совпадении полных входов. Подробности и доказательства: [Core reuse](live-dev/core-reuse.md).

Cache hit повторно проверяет receipt, текущие входы, target/toolchain и SHA-256 EXE. Receipt schema 1 сохраняется на диске, но по новому алгоритму не принимается. Подмена EXE или receipt отклоняется.

Классификация использует фактическое изменение native inputs, а не только путь:

- `frontend-css`, `frontend-js`, `frontend-html` — без Rust compilation;
- `frontend-core` — изменён `dev-runtime.js` или другой embedded native input, требуется Builder Core;
- `metadata`, `ci`, `external` — документация, CI или unrelated-файл при неизменных реальных входах не вызывают компиляцию;
- `core`, `full` — изменён native input либо неизвестный вход, для которого требуется консервативная сборка.

## Builder: горячее обновление frontend

- **CSS** применяется in-place через проверенный `dev_frontend_asset` с `expected_sha`.
- **JS/HTML/CSS** получают один verified bundle, привязанный к project и полному SHA. Pending и last-good bundle хранятся в `sessionStorage`; failed SHA не retry-ится в цикле, новый SHA разрешён.
- JS выполняется через native `WebviewWindow.eval` только после повторной проверки expected SHA, clean worktree и classification. Page-side `new Function`/eval и ослабление Stable CSP `'unsafe-eval'` не используются.
- После staging bundle выполняется automatic frontend document reload без компиляции Rust и без restart Core. При ошибке восстанавливается last-good bundle либо embedded Builder.
- Изменение самого `dev-runtime.js` меняет `native_key`, поэтому требует Core build/restart и не выдаётся за hot reload.

## Builder: адресная сборка, restart и счётчики

Для изменённого Builder Core выполняется только `cargo build --profile live-dev --locked` с session-local `CARGO_TARGET_DIR`. Это адресная сборка компонента Builder Core, а не утверждение о per-file Rust recompilation; инкрементальность определяется Cargo. В Windows MSVC экспериментальный rust-lld доступен только при явном DBM_DEV_LINKER=rust-lld; штатный target сохраняется.exe` из pinned toolchain с изолированным `t-rust-lld`; штатный `t` и fallback сохраняются. Подробности и статус замеров — в [Rust performance A3](live-dev/rust-performance-a3.md).

Кандидат получает `running_sha`, `last_good_sha` и `last_good_key` только после успешного health ack нового процесса за 30 секунд. При spawn/health/save error candidate process останавливается, а предыдущие running/last-good identity восстанавливаются. Verified EXE, pending SHA и пользовательские файлы сохраняются. Возврат к Stable также требует отдельный health ack; при ошибке DEV data остаются на месте.

Счётчики разделены:

- `compile_count` увеличивается только при реальном старте `cargo build`, включая завершившуюся ошибкой компиляцию;
- cache hit и frontend/metadata publication его не увеличивают;
- `publication_count` считает успешные публикации Studio ready worktree отдельно; A1 native compilation не включается в Builder `compile_count`.

`logs/dev.jsonl` и `core-*.log` хранят события и `duration_ms`. UI отдельно показывает длительность последней операции и время принятия команды. Измерение отклика mock UI не является физическим Instant Build `≤1 s`.

## Studio A1: contract v2 publication и validated running

Выбранный проект и доверенный A1 runtime — разные параметры. В частности, в Studio main v0.1.51 (`8a80aa40b9bd`) отсутствует `apps/desktop/dev/live.mjs`, хотя он присутствует в Develop. В панели Live DEV выберите отдельную доверенную копию через поле **Studio A1 runtime**. Builder запоминает путь, проверяет canonical origin выбранной копии и не допускает runtime внутри каталога изолированных DEV-сессий. Отдельная копия должна иметь чистый Git status. Пустое поле оставляет прежнее поведение (runtime из текущей копии, если он имеется). Builder не переключает main, не скачивает и не исполняет автоматически runtime из отслеживаемой feature-ветки. Отсутствующий файл диагностируется с полным путём и инструкцией, а зависимости устанавливаются только по явной команде владельца в отдельной копии.

Пример подготовки отдельной копии на Windows (папка должна быть новой; ревизия ниже проверена на наличие A1 v2 и lock-файла 2 января 2027 г.):

```powershell
$trusted = "$env:USERPROFILE\drmLLMstudio-A1"
git clone --branch develop --single-branch https://github.com/dreamkinRU/drmLLMstudio.git $trusted
git -C $trusted checkout --detach 0a4287f02607dfd6bad91a3ff3aacca0193bf120
npm --prefix "$trusted\apps\desktop" ci
```

Эта команда устанавливает зависимости только отдельной копии; Rust/Studio/Builder не собираются. Не выполняйте её в рабочем main. Затем укажите `$trusted` в поле **Studio A1 runtime**.

Для Studio требуется отдельная trusted copy с `apps/desktop/dev/live.mjs`, экспортами `ready`, `follow`, `serve`, literal `dbm-dev-contract-v2` и pinned `apps/desktop/node_modules/esbuild/package.json`. SHA-256 набора runtime (`live.mjs`, `native.mjs`, `client.js`, `client-core.mjs`, esbuild package и package-lock при наличии) и optional EXE закрепляются в identity сессии; их изменение во время активной сессии блокирует запуск. Файлы Studio этим PR не редактируются.

Builder переиспользует существующий clean `<session>/worktrees/<sha>` и атомарно пишет `ready.json` через `updating → ready` с:

- `contract: "dbm-dev-contract-v2"`;
- `sourcePath: "worktrees/<40-lowercase-sha>"`;
- `kind`: `frontend`, `native`, `runtime` или `metadata`;
- не более 50 validated `changedPaths`.

Last-good source не заменяется staging/backup цепочкой. Recovery завершает чистый worktree publication из marker/session record, сохраняет pending и не удаляет пользовательские файлы. V1 fixtures сохраняют прежний `source`/transaction behavior; новый A1 runtime использует v2.

Классификация Studio разделяет:

- `frontend` — ready worktree publication, после которой A1 выполняет esbuild/HMR без Rust Core;
- `metadata` — ready generation не меняется, esbuild не запускается;
- `studio-native-pending` — A1 получает адресный native worktree и выполняет targeted build/safe restart;
- `studio-runtime-pending` — Runtime/Shader остаётся fail-closed pending и не публикуется как buildable native.

Публикация меняет `published_sha` и `publication_count`, но не `running_sha` и не `last_good_sha`. Это component-level addressed build; per-file Rust recompilation Builder не заявляет, frontend bundle строит A1 esbuild.

A1 атомарно пишет `running.json` mode `0600` с `schema: "dbm-dev-running-v1"`, contract v2, `sourceSha`, `readySha`, monotonic `generation`, `revision`, `state` и `kind`. Frontend running требует `bundleSha256` и `cssSha256` после успешного esbuild digest. Native running требует contained `artifactPath`, verified `artifactSha256` и fresh native lifecycle. Pending содержит sanitized `error` и не подтверждает running.

Builder независимо проверяет schema, exact/stale SHA, generation, digests, artifact containment и native/frontend input digest. Frontend status не закрывает pending native; native status не закрывает изменившийся frontend. Invalid status fail-closed и не меняет last-good. Ошибка записи A1 status не очищает `restartRequired`.

Supervisor запускает Node из trusted Studio copy, а не из monitored worktree. Loopback URL обязан иметь random 32-lowercase-hex prefix. `appdata` должен быть ordinary direct child сессии; symlink/reparse point отклоняется. На Windows owned process tree помещается в Job Object. После unexpected exit возможны не более трёх retry через 2 секунды; счётчик попыток сбрасывается после 30 секунд stable running. Secret-like output redacted, capability URL показывается только в локальном snapshot и не записывается в journal.

Интерфейс зафиксирован в [drmLLMstudio#575](https://github.com/dreamkinRU/drmLLMstudio/issues/575) и общем `TEAM_PROTOCOL.md`. Реальный A1↔Builder cross-process watch, native build и physical automatic restart остаются **NOT_RUN**, несмотря на source/mock PASS.

## Проверки и границы

Локальные проверки текущего пакета:

```bash
node --check portable-next/ui/app.js
node --check portable-next/ui/dev-runtime.js
node --test \
  tests/packaging/test_dev_runtime.cjs \
  tests/packaging/test_dev_mode_ui.cjs \
  tests/packaging/test_source_guard_ui.cjs \
  tests/packaging/test_doctor_ui.cjs \
  tests/packaging/test_one_click_update_ui.cjs \
  tools/dev/builder_ui.test.mjs
python -B tests/dev/test_live_source.py -v
python -B tests/dev/test_live.py -v
```

Дополнительный Linux harness подключает неизменённый production `dev_mode.rs`, реальные Tauri/serde types, временные Git repo/worktree/files/processes; заменяются только cross-platform shell-обёртки. Он проверяет input-based cache reuse/rejection, metadata/frontend skip, dirty isolation, health ack/restart/rollback, Studio contract/publication/recovery, appdata symlink rejection и loopback child. Это дополнение, не замена Windows-тестам.

Production compile check:

```bash
CARGO_HTTP_CAINFO=/path/to/trusted-ca-bundle.crt \
RC_x86_64_pc_windows_msvc=/usr/bin/llvm-rc-19 \
cargo check --target x86_64-pc-windows-msvc --locked \
  --manifest-path portable-next/Cargo.toml
```

Windows test executable командой `cargo test --target x86_64-pc-windows-msvc --locked --manifest-path portable-next/Cargo.toml dev_mode::tests --no-run` в текущей Linux-среде останавливается на `linker link.exe not found` после compilation production/test code. Это **BLOCKED**, не passed test run. TLS не отключался, кэши не очищались.

**NOT_RUN:** физический Windows 10/WebView2, реальная release Core compilation и запуск EXE, реальный Core cache hit, живой GitHub watch, реальный A1 esbuild/HMR и native build, physical restart/recovery/SQLite/GPU, Instant Build `≤1 s`, тяжёлый CI, самоприёмка и публикация. Runtime/Shader и Shader Freeze не изменялись.

## Отдельные source-viewer команды

Прежние `tools/dev/live.py`, `tools/dev/live_source.py` и `tools/dev/builder_ui.mjs` остаются отдельными локальными source-viewer инструментами. Они не заменяют встроенный orchestrator и не доказывают native Live DEV.

```powershell
python -B tools/dev/live.py --session "$env:LOCALAPPDATA\drm-dev\builder"
python -B tools/dev/live.py --studio ..\drmLLMstudio --session "$env:LOCALAPPDATA\drm-dev\studio"
python -B tools/dev/live_source.py --project drmBuildManager --session C:\drm-dev\builder --watch
node tools/dev/builder_ui.mjs --session C:\drm-dev\builder
```

Для них нужны Git с `git switch`/`git init -b`, Python 3.9+ и Node.js 22. Используйте отдельную папку сессии вне рабочих копий. Browser viewer Builder показывает статический mock layout: JavaScript рабочей копии проверяется на синтаксис без выполнения, команды Tauri и сборка недоступны. Studio browser view исполняет JavaScript страницы; не вводите туда рабочие секреты. Source synchronization не запускает сборку, установку зависимостей или код загруженной ветки.
