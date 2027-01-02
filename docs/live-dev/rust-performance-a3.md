> Integration override: default and auto both retain the existing Cargo linker until Windows measurements. Explicit rust-lld is opt-in; automatic runtime fallback is not integrated. A1/A2 identity and receipt logic take precedence. Historical A3 proposal and test evidence below describe the original agent branch, not the merged candidate.

# Live DEV Rust performance A3

База: `bbbfc1ef7ef27a1d436820fe985b52201a17e952` (`origin/develop`). Область: только Builder Live DEV, выбор compiler/linker configuration и benchmark. Статус кода: **READY FOR REVIEW**. Физическая Windows 10/WebView2 приёмка: **NOT_RUN**. Целевые 3–5 с: **NOT_MEASURED**, не подтверждены.

## Согласуемая граница изменения

В `portable-next/src/dev_mode.rs` добавлены выбор linker, его вход в `CoreIdentity` и fallback. Это граница, требующая согласования Team Lead через описание PR. Не изменяются Git pipeline, очередь ревизий, классификация изменений, схема verified receipt, проверка SHA-256, безопасный restart, frontend reload и семантика повторного использования EXE. `Cargo.toml`, release profile, Stable/RC, workflows и Shader Freeze не изменялись.

## Сравнение профилей

| Параметр | Live DEV до A3 | Live DEV после A3 | Release — unchanged |
|---|---|---|---|
| Наследование | `dev` | `dev` | Отдельный `release` |
| `opt-level` | `0` | `0` | `"s"` |
| `debug` | `0` | `0` | Не задан; `strip=true` |
| `incremental` | `true` + `CARGO_INCREMENTAL=1` | Без изменений | Не включён профилем |
| `codegen-units` | `256` | `256` | `1` |
| `lto` | `false` | `false` | `true` |
| `panic` | `unwind`, inherited from `dev` | Без изменений | Не изменён |
| `strip` | `none`, inherited from `dev` | Без изменений | `true` |
| Build override | `opt-level=0`, `debug=0` | Без изменений | Не изменён |
| Linker | Штатный выбор Cargo/MSVC | `auto`: bundled `rust-lld` при успешном probe, иначе штатный выбор | Не изменён |
| Cargo target | `<session>/t` | Default: `<session>/t`; rust-lld: `<session>/t-rust-lld` | Не изменён |

`codegen-units=256` уже соответствует гранулированному incremental-reuse; уменьшать его вслепую не требуется. `panic=abort` не включён: это меняло бы поведение DEV и не имеет измеренного выигрыша. Параллелизм Cargo не ограничен: на 48 потоках остаётся штатный выбор Cargo, а `CARGO_BUILD_JOBS` можно сравнить отдельным benchmark run. Пиковое потребление памяти на 64 ГБ пока **NOT_MEASURED**.

## Найденные факты и причины затрат

- В базовой ревизии уже есть стабильный `build/source` и общий `<session>/t`; смена published `worktrees/<sha>` не должна сама инвалидировать incremental cache. Очередь и worktree в A3 не менялись.
- Предыдущий `CoreIdentity` не учитывал target-specific linker/rustflags, wrappers и `CARGO_PROFILE_LIVE_DEV_*`. Теперь эти входы добавлены в digest. Порядок прежних переменных сохранён; при отсутствии новых переменных default toolchain string не меняется.
- `build.rs` выдаёт новый `DBM_BUILD_TIMESTAMP` при повторном запуске build script. Это кандидат на лишнюю invalidate главного crate, но файл общий со Stable и значение видно в frontend footer. Без раздельного профиля его не меняли и не выдают за доказанную первопричину 7,81 с.
- Главный исследуемый резерв — отдельная линковка Tauri/WebView2 приложения. До Windows-замера нельзя честно назвать её долю в 7,81 с.

## Выбор linker и fallback

На pinned Rust 1.100.1 проверено, что `-C linker-features=+lld` для `x86_64-pc-windows-msvc` отклоняется stable compiler как unstable. Поэтому реализована stable-комбинация:

- `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=<sysroot>/lib/rustlib/x86_64-pc-windows-msvc/bin/rust-lld.exe`;
- `CARGO_ENCODED_RUSTFLAGS=-Clinker-flavor=lld-link`.

`rust-lld.exe` берётся только из canonical `rustc +1.100.1 --print sysroot`, путь должен оставаться внутри toolchain, а `-flavor link --version` должен успешно вернуть LLD. МSVC CRT и Windows SDK по-прежнему обязательны; отдельная установка LLVM не требуется. Совместимость конечного Tauri/WebView2 EXE на Windows 10 должна быть подтверждена benchmark и smoke launch — сейчас **NOT_RUN**.

Режимы `DBM_DEV_LINKER`:

- `auto` — значение по умолчанию; при отсутствии или ошибке probe используется прежняя конфигурация. Любые внешние `RUSTFLAGS`, target linker/rustflags или repo/CARGO_HOME config с `linker`/`rustflags` также оставляют прежнюю конфигурацию, чтобы не перезаписать пользовательские аргументы.
- `default` — явно сохранить штатный выбор Cargo/MSVC.
- `rust-lld` — строгий диагностический режим: отсутствующий probe или конфликт flags даёт ошибку без молчаливой подмены.

Если automatic rust-lld build завершился именно ошибкой линковки (`error: linking with`, `lld-link: error` или `rust-lld: error`), A3 пересчитывает identity для `default`, сначала проверяет существующий verified EXE и только при cache miss повторяет Cargo с прежним `<session>/t`. Ошибки Rust-кода, отмена и timeout fallback не запускают. Оба реальных Cargo start учитываются в `compile_count`. Явный `rust-lld` не делает runtime fallback.

## Влияние на кэши

| Случай | Verified key | Incremental target | Сохранность |
|---|---|---|---|
| Default без новых env | Прежний алгоритм и домен `dbm-core-inputs-v3-live-dev` | `<session>/t` | Файлы не удаляются |
| Успешный automatic/explicit rust-lld | Новый digest: путь, версия LLD и `lld-link` добавлены в toolchain identity | Новый `<session>/t-rust-lld` | Первый build холодный; старый `t` не перезаписывается |
| Runtime fallback | Пересчёт на default key | Прежний `<session>/t` | Сначала проверяется verified default EXE |
| Stable/RC/release | Не меняется | Не меняется | Отдельные профили и кэши не затронуты |

Существующие кэши не очищаются. Смена linker намеренно разделяет binary identity: EXE, собранный одним linker, не принимается как артефакт другого.

## Воспроизводимый Windows benchmark

Требования: native Windows 10 x64, Windows PowerShell 5.1, уже установленные pinned Rust 1.100.1, MSVC x64 и Windows SDK. Дополнительный interpreter или LLVM не нужен.

```powershell
powershell -NoProfile -File .\tools\performance\live_dev_benchmark.ps1 -Iterations 5
```

Необязательные параметры: `-RepoRoot`, `-OutputRoot`, `-Jobs 8`, `-SkipLaunch`. По умолчанию выполняется smoke launch; `-SkipLaunch` записывает launch=`NOT_RUN` и общий статус `PARTIAL`. Каждый run создаёт уникальный каталог под `%LOCALAPPDATA%\drmBuildManager\live-dev-benchmark`, не очищает прежние results/targets и не изменяет пользовательские исходники. Cargo config с `linker`/`rustflags` в isolated ancestry или CARGO_HOME блокирует run: для сравнения нужна нейтральная конфигурация, а не молчаливая перезапись flags.

Сценарий копирует `portable-next` и compile-time inputs `profiles/**`, `tools/modular/**` в isolated source, записывает source SHA/tree SHA и SHA-256 dirty status без путей, добавляет только в копии `live_dev_benchmark_probe.rs` и последовательно меняет одну константу `0 → 1 → … → N`. Обе конфигурации используют один source path и одинаковые значения; targets разделены. Для каждой конфигурации отдельно записываются:

1. один cold build;
2. no-op после cold и после каждого incremental build;
3. не менее пяти тёплых small-change builds по умолчанию;
4. Rust/Cargo версии, linker path/version, profile settings, `CARGO_BUILD_JOBS`, incremental directory, EXE size/SHA-256 и smoke launch;
5. median/min/max для Cargo wall time, `rustc` wall time, `rustc` без вложенного linker wait и linker wall time;
6. peak memory как `null`/`NOT_MEASURED`, поскольку script не имеет Job Object peak counter.

`tools/performance/rust_build_stopwatch.rs` компилируется pinned rustc в native EXE. Он сохраняет только numeric timing records, не аргументы и не пути. `rustcWithoutLinkMs = max(0, rustc wall - nested linker wall)` для каждого invocation; суммы параллельных invocations не выдаются за wall time. Cold, no-op и incremental summaries не смешиваются. Порядок конфигураций фиксирован (`msvc`, затем `rust-lld`), thermal/background-load effects не рандомизированы — это известное ограничение сравнения.

Итоги: `report.json` и `summary.md` в каталоге run. Локальные `report.json` и logs могут содержать частные пути; перед публикацией их нужно проверять отдельно.

## Результаты

| Показатель | Значение | Класс доказательства |
|---|---|---|
| Медиана до A3 | 7,81 с | Предоставлена задачей; независимо не воспроизведена |
| Лучшая компиляция до A3 | 7,23 с | Предоставлена задачей; независимо не воспроизведена |
| Медиана A3 incremental | **NOT_MEASURED** | Windows benchmark не запускался |
| Цель 3–5 с | **NOT CONFIRMED** | Нет физических замеров |
| Separate rustc/link | Сценарий готов; продуктовые числа **NOT_RUN** | Synthetic stopwatch probe только проверяет records |
| EXE size и launch A3 | **NOT_RUN** | Нет Windows build/launch |
| Peak memory | **NOT_MEASURED** | `null`, не `0` |

## Выполненные проверки

- `cargo +1.100.1 check --profile live-dev --target x86_64-pc-windows-msvc --tests --locked --manifest-path portable-next/Cargo.toml` — **PASS**, Rust/Cargo 1.100.1; использованы временные open-source LLVM 19 `llvm-rc` и trusted CA bundle. Это source/typecheck, не Windows link или запуск.
- Такой же `cargo check --target x86_64-pc-windows-msvc --tests` для standard `dev` — **PASS**.
- Stable probes `-C linker-flavor=lld-link` и `-C linker-flavor=msvc` с `--emit metadata` на Rust 1.100.1 — **PASS**. Probe `linker-features=+lld` для MSVC отклонён compiler ожидаемо и не используется.
- `rust_build_stopwatch.rs` скомпилирован Rust 1.100.1; synthetic nested rustc/link probe создал одну `rustc` и одну linked `link` record с корректным `wrapperPid` — **PASS**. Это не performance result.
- `rustfmt +1.100.1 --edition 2021 --emit stdout` для изменённых Rust files и `git diff --check` — **PASS**.
- PowerShell parser/run: **NOT_RUN**, в sandbox нет Windows/PowerShell. Windows benchmark, MSVC/lld-link product link, WebView2 launch и physical acceptance: **NOT_RUN**.

## Известные ограничения

- Нет измеренного доказательства, что linker является dominant cost на целевом ПК; поэтому не менялись CGU, panic, debug assertions и parallelism.
- Первый rust-lld build холодный из-за isolated target. Сравнивать нужно тёплые repeated runs, не первый build.
- Benchmark wrappers добавляют небольшой overhead; обе конфигурации инструментированы одинаково, но absolute times не равны неизмерённому продукту без wrappers.
- Нет Job Object memory peak и рандомизации порядка конфигураций.
- Детекция строк fallback покрыта добавленным unit test: typecheck **PASS**, execution **NOT_RUN**. Runtime fallback и реальная incompatible-link scenario на Windows остаются **NOT_RUN**.
