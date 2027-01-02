# Live DEV performance v2

Актуальное продолжение A3 по выбору linker, изоляции кэша и воспроизводимому Rust-benchmark: [Rust performance A3](rust-performance-a3.md). Физические Windows-замеры и целевые 3–5 с в нём остаются **NOT_RUN/NOT_MEASURED**.

## Область и статус доказательств

Пакет меняет оркестрацию Builder Live DEV в `portable-next/src/dev_mode.rs`, добавляет независимые примитивы очереди, failure guard, restart gate и монотонные метрики в `portable-next/src/dev_performance.rs`, а также явный `build-override` для профиля `live-dev`.

Не изменялись `portable-next/ui/**`, Studio A1, GitHub workflows, `main`, Stable, RC, Runtime/Shader и Shader Freeze. Существующие дисковые кэши не очищаются. Публикация Studio contract v2 и горячее frontend-обновление сохраняют прежние команды.

Целевые 3–15 с для повторной небольшой Rust-сборки и <1 s для запуска готового результата — **цели, не измеренные результаты**. Физический Windows 10/WebView2 прогон в sandbox не выполнялся.

## Аудит пути от GitHub SHA до запуска

| Найденная причина потери времени или риска | Было | Стало |
|---|---|---|
| Опрос GitHub остановлен на всю компиляцию | `process_once` держал worker в Cargo, новые SHA узнавались только после build и очередного 8-секундного сна | Во время Cargo отдельный bounded `fetch` каждые 8 с заполняет latest-wins очередь; устаревший кандидат не переключается |
| Нестабильный абсолютный путь источника | Каждая ревизия собиралась в новом `worktrees/<sha>`, хотя `CARGO_TARGET_DIR` был общим | Отдельный `build/source` создаётся один раз на сессию и переставляется только fast-forward `git checkout --detach`; published `worktrees/<sha>` остаются неизменяемыми |
| Повторные проверки toolchain и hash inputs | `core_key` повторно вызывался для target, running, cache lookup и build; каждый вызов заново запускал `rustc`/`cargo` и читал graph | Identity вычисляется один раз на ревизию и передаётся по этапам; `last_good_native_key` переиспользуется, fallback для старой session сохранён |
| Повторное хеширование frontend и receipts по SHA | Те же четыре UI файла читались повторно, одинаковые inputs получали новый receipt на каждый SHA | Готовые digests из `CoreIdentity` переиспользуются; receipt адресуется hash содержимого, legacy SHA receipt читается, но не удаляется |
| Restart без повторной проверки безопасного момента | Занятость проверялась только при `dev_start`; кандидат мог переключить процесс во время пользовательской операции | Gate проверяется до spawn и после health ack; финальный activation guard блокирует новые Stable build/launch до выхода старого процесса |
| Кандидат копировался прямо в рабочий cache | Ошибка копирования/receipt могла оставить частичный accepted path | EXE и receipt готовятся в изолированном `cache/staging/<nativeKey>-<nonce>`, затем каталог атомарно переименуется в `cache/verified/<nativeKey>` |
| Повтор ошибочной ревизии после восстановления | Подавление опиралось главным образом на `tracked_sha` и текущую phase | Persistent `FailureGuard` блокирует сборку failed SHA до появления другого SHA; polling для обнаружения нового коммита продолжается |
| Гонка передачи `update.lock` | Новый процесс мог немедленно получить `failed`, пока старый owner ещё выходит | Ограниченное ожидание до 10 s; concurrent owner по-прежнему не допускаются, stale lock сохраняется для диагностики |
| Нет структурированной телеметрии | Только общая строка operation и отдельные `duration_ms` | Additive `queue`, `cache`, `activeOperation`, `candidate*`, `restartDeferredReason`, `stageMetrics` и `lastGoodSha` |
| Build scripts наследовали лишние debug-настройки | У `live-dev` был быстрый основной profile, но build override не был явно зафиксирован | `opt-level = 0`, `debug = 0` заданы и для `build-override`; `CARGO_INCREMENTAL=1` явно передаётся Cargo |

Node/npm не добавлялись в Builder Core path. Studio frontend по-прежнему собирается доверенным A1 esbuild/HMR; metadata и безопасные frontend-изменения не вызывают Builder Rust compilation. Runtime/Shader остаются fail-closed pending.

## Переиспользование incremental target

1. Published source для запуска и contract v2 остаётся в `worktrees/<40-sha>` и проверяется на dirty state.
2. Компиляция использует отдельный стабильный `build/source`. Перед сменой SHA проверяются detached HEAD, clean status и `merge-base --is-ancestor`; `reset`, `clean`, `stash` и force не применяются.
3. `CARGO_TARGET_DIR=<session>/t` сохраняется между ревизиями. Cargo владеет fingerprints и incremental artifacts; Ready EXE никогда не считается годным только потому, что файл найден в `target`.
4. Verified binary cache остаётся content-addressed. Новые entries публикуются в `verified/<nativeKey>`; `nativeKey` исключает только hot-reloadable `index.html`, `app.js`, `style.css`, а полный `key` сохраняется в receipt как provenance точных compile inputs. Toolchain, target, flags и profile входят в identity. SHA и tree SHA сохранены в receipt, а prepared candidate отдельно хранит `sourceSha` и `targetSha`.
5. Несовместимые бинарные кэши не объединяются: повторный launch требует schema 2, matching nativeKey/toolchain/target, проверенный full source key, contained path и повторный SHA-256 EXE/receipt. Legacy `verified/<fullKey>` доступен только для exact full-key hit и не перезаписывается.
6. Неполный каталог без receipt при публикации не удаляется: он переносится в `cache/quarantine/<key>-<nonce>`. Существующий accepted receipt параллельно не перезаписывается.

Первая сборка после изменения `Cargo.toml` может обоснованно инвалидировать fingerprint, потому что изменился профиль. Последующие ревизии с теми же inputs используют тот же stable path и target. Инвалидация только из-за одного SHA не выполняется.

## Latest-wins и исключение дублей

- Одна сессия имеет один worker и один `update.lock`; одинаковая ревизия не компилируется параллельно.
- Во время сборки `A` пришедший `B` становится `pendingSha=B`. Пришедший потомок `C` заменяет `B` и увеличивает `coalescedCount`; промежуточный worktree `B` не создаётся.
- Повторный poll того же `C` не меняет очередь и не увеличивает счётчик.
- После сборки `A` кандидат `A` сохраняется в verified cache и `preparedCore`, но не запускается, если очередь уже содержит более новую ревизию. Сразу читается последний remote SHA.
- Если native inputs `C` совпадают с prepared/verified inputs, применяется candidate или cache reuse без повторной компиляции, а `targetSha` обновляется до `C`. Если native inputs изменились, prepared candidate отклоняется и собирается только `C`.
- Новая queue generation обязана быть потомком предыдущей pending revision. Rewritten history останавливает переключение и требует новую сессию без force.
- Failed SHA не retries в цикле. Новый SHA снова разрешён; счётчик и причина видны frontend.

## Изолированный кандидат и безопасная замена

1. Cargo собирает новую версию, пока текущий DEV процесс и его UI продолжают работать в отдельном потоке.
2. После build повторно проверяются clean source, tree/input identity, toolchain и target.
3. EXE копируется в staging, проверяется SHA-256; receipt записывается до атомарной публикации каталога.
4. Перед каждой попыткой activation повторно проверяются containment, receipt schema, full source key, target nativeKey, source/target SHA, toolchain и SHA-256 candidate EXE.
5. Gate до spawn и после health ack проверяет `job.running`, `job.updating`, запущенное пользовательское приложение и наличие более новой queue revision.
6. При занятости кандидат остаётся готовым, `running_sha` и `last_good_sha` не меняются, а frontend получает `restartDeferredReason`. Повторная попытка использует тот же verified EXE без компиляции.
7. На финальном gate activation guard не даёт начать новый Stable build/launch между проверкой и `exit`. При `Deferred`, `Superseded` или ошибке guard снимается.
8. При ошибке spawn/health/save candidate process останавливается. Предыдущий процесс не был завершён, его running/last-good identity восстанавливается; verified candidate и pending SHA сохраняются для диагностики.
9. `running_sha` и `last_good_sha` обновляются только после health ack и повторного успешного gate. `candidateReady=true` само по себе не означает, что кандидат запущен.

## Frontend contract — additive поля `DevSnapshot`

Существующие команды `dev_start`, `dev_status`, `dev_stop`, `dev_frontend_asset`, `dev_frontend_bundle`, `dev_frontend_javascript` и все прежние поля сохранены. Frontend не передаёт новых arguments; `AppState` в `dev_status` injectable Tauri state, а не IPC parameter.

Новые поля сериализуются в `camelCase`:

```json
{
  "lastGoodSha": "40-lowercase-hex или пустая строка",
  "queue": {
    "pendingSha": "40-lowercase-hex или null",
    "buildingSha": "40-lowercase-hex или null",
    "coalescedCount": 0,
    "latestWins": true,
    "failedSha": "40-lowercase-hex или null",
    "failureCount": 0
  },
  "cache": {
    "hit": false,
    "key": "64-lowercase-hex или null",
    "nativeKey": "64-lowercase-hex или null",
    "targetReused": null
  },
  "activeOperation": {
    "phase": "starting | updating | building | restarting",
    "sha": "40-lowercase-hex или null",
    "message": "строка",
    "elapsedMs": 0
  },
  "restartDeferredReason": "строка или null",
  "candidateSha": "40-lowercase-hex или null",
  "candidateReady": false,
  "stageMetrics": [
    {
      "stage": "cargo.build",
      "sha": "40-lowercase-hex",
      "status": "ok | error | deferred | superseded",
      "durationMs": 0,
      "cacheHit": false
    }
  ]
}
```

Семантика:

- `activeOperation` равно `null` вне активных фаз. `elapsedMs` измеряется `Instant` от смены phase/message/SHA; это не общее время ревизии.
- `queue.pendingSha` хранит только последнюю ожидающую ревизию, не массив. `coalescedCount` — накопленное число замен pending внутри сессии, не длина очереди.
- `queue.buildingSha` показывает ревизию на cache lookup/Cargo preparation и очищается после подготовки или ошибки.
- `cache.hit` дублирует прежний `cacheHit` для структурированного consumer. `targetReused=true` означает, что общий target уже существовал и был намеренно переиспользован; это **не доказательство** incremental cache hit. `null` — сборка ещё не выполнялась или reuse не измерялся.
- `candidateReady` относится только к проверенному артефакту и вычисляется из persisted `preparedCore`; `candidateSha` равен его `targetSha`. Для подтверждения запуска использовать `runningSha`, `lastGoodSha` и phase.
- `restartDeferredReason` заполняется только при отложенном переключении; устаревший кандидат вместо этого получает `Superseded` и новое значение `operation`.
- `stageMetrics` хранит последние 80 записей текущего процесса и не записывается в `session.json`. `cacheHit` опционально и может отсутствовать. Все `durationMs` получены на монотонных `Instant`; UNIX time используется только для журнальных timestamps.

Stage names: `git.revision`, `git.poll`, `git.queue`, `inputs.identity`, `frontend.verify`, `cache.lookup`, `cache.existing`, `cargo.build`, `candidate.publish`, `restart.gate`, `revision.total`. Статус `error` записывается для завершившегося с ошибкой этапа; `deferred` и `superseded` относятся к restart gate. Для Git-этапов additive поля `networkMs` и `localMs` разделяют ожидание `git fetch` и локальную обработку; `git.poll` сохраняет холостой опрос отдельно от исходной обработки ревизии. Подробности оптимизации A2 — в [Git/input pipeline performance](git-input-performance.md).

## События `dev-event`

Payload прежний: `{ timestamp, kind, message, sha, durationMs }`; обязательных новых полей нет. Structured queue/cache/phase data frontend получает через `dev_status`, а не разбор текста события.

| `kind` | Назначение |
|---|---|
| `queue` | Новая latest-wins revision, coalescing, superseded candidate или ошибка опроса без остановки Cargo |
| `build` | Start/progress/result Cargo; `compile_count` меняется только при реальном старте Cargo |
| `cache` | Cache hit или атомарно опубликованный verified candidate |
| `core-reuse` | Повторное использование running/native/exact cache Core |
| `candidate-reuse` | Prepared candidate принят для нового target frontend |
| `compilation-avoided` | Cargo не запущен; в message указана причина |
| `candidate-rejected` | Candidate отклонён с причиной incompatibility/provenance/SHA-256 |
| `restart` | Health ack либо причина deferred restart |
| `recovery` | Ошибка candidate и сохранение предыдущей working version |
| `error` | Ошибка ревизии; failed SHA подавляется до нового SHA |

## Проверки текущего пакета

Выполнено в sandbox:

- Production Rust sources и test code: `cargo check --target x86_64-pc-windows-msvc --tests` через временный harness в `target/`, не включаемый в commit, с теми же production modules и Tauri types — **PASS**. Harness не выполняет Windows resource compilation и не заменяет product build.
- `dev_performance.rs`: 4/4 native unit tests **PASS** — latest-wins/dedup, failure guard, restart gate, bounded monotonic metrics.
- `node --test tests/packaging/test_dev_runtime.cjs tests/packaging/test_dev_mode_ui.cjs`: 18/18 **PASS**.
- `python -B tests/dev/test_live.py -v` и `python -B tests/dev/test_live_source.py -v`: 3/3 и 12/12 **PASS**.
- `cargo metadata --no-deps --offline` и `git diff --check` — **PASS**.
- Новые `dev_mode` regression tests добавлены и typechecked: Git latest-wins без промежуточного worktree, stable build path, content-addressed frontend receipt, defer до spawn и после health ack, candidate receipt/EXE verification, additive snapshot и defaults для старого `session.json`. Исполнение Windows test binary здесь **NOT_RUN**.

Полный product `cargo check` остановился в `tauri-winres` из-за отсутствующего `llvm-rc` до compilation crate; это **BLOCKED**, не PASS. Не отключался TLS и не подменялся product `build.rs`.

Дополнительный `test_source_guard_ui.cjs` не относится к diff: 32 теста падают с `self.setAttribute is not a function`. Такой же прогон на archived `origin/develop` дал 0/32 PASS, поэтому regression этим пакетом не вызвана. UI по условию задачи не изменялся.

## Что измерить на физическом Windows 10

1. Cold build, warm same inputs, metadata-only new SHA, frontend-only, native small change и new published worktree. Отдельно записать wall time каждого `stageMetrics.stage`, число реальных Cargo starts и incremental cache hit/miss по Cargo output.
2. Подтвердить целевые 3–15 s и <1 s только на одинаковом оборудовании и сравнимых inputs. Сейчас оба показателя **NOT_MEASURED**.
3. Во время длинной сборки `A` отправить `B`, затем `C`: дождаться только запуска `C`, проверить absence компиляции `B`, одного owner и отсутствия двух simultaneous Cargo.
4. Начать пользовательскую Stable build/launch до spawn и во время health wait: candidate должен остаться ready, old process жив, restart deferred; после завершения операции повторить без новой компиляции.
5. Inject spawn error, early exit, wrong health PID, timeout и save error: проверить last-good, absence автоматического retry failed SHA и сохранность pending/verified files.
6. Проверить handoff `update.lock`, переключение `develop` ↔ `feature/*`, rewritten history refusal и отсутствие гонки двух workers.
7. Проверить frontend-only с нулём Rust compilation, metadata с нулём esbuild/Rust, tamper receipt/EXE, quarantine неполного staging и чтение legacy receipts.
8. Проверить WebView responsiveness во время Cargo, structured snapshot у frontend, DEV data isolation, неизменность Stable/pользовательских данных и Shader Freeze.

Тяжёлый CI, полная release-приёмка, независимая Shader-сборка и публикация этим пакетом не запускались.
