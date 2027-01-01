# DEV → RC: единый QA-сценарий Builder и Studio

Область: issue `dreamkinRU/drmBuildManager#109`, агент A4. Один и тот же `tools/qa/drm-acceptance.ps1`, статический тест и этот checklist используются в Builder и Studio. Корни передаются явно или определяются по соседним checkout. Перед публикацией обоих PR файлы сравниваются byte-for-byte; итоговые SHA-256 фиксируются во внешнем REVIEW, чтобы отчёт не содержал самоссылающийся hash.

## Классы результатов

| Класс | Значение | Что он не доказывает |
|---|---|---|
| `REAL` | Фактически выполненная проверка на указанном SHA: source inspection, статический тест, локальный targeted test или read-only inventory. Окружение и scope указываются отдельно. | Автоматически не является продуктовым или физическим PASS. |
| `SYNTHETIC` | Временный filesystem/Git fixture, state model, mock evidence или duration такого fixture. Даже фактически выполненный fixture остаётся synthetic. | Не тестирует продуктовый A1/A2/A3 код, реальное окно, SQLite, компилятор, GPU или trusted GitHub source. |
| `PHYSICAL` | Фактическая продуктовая операция на Windows 10 x64 с требуемым hardware и точными артефактами. | Inventory GPU или наличие EXE без продуктовой операции не относится к этому классу. |
| `NOT_RUN` | Проверка не выполнялась. `UNAVAILABLE`, `BLOCKED`, `STALE` и `FAIL` фиксируются отдельно и не подменяются на `NOT_RUN`. | Отсутствующий результат нельзя считать PASS или нулём. |

Fixture PASS не закрывает продуктовый gate. В JSON report результата верхнего уровня поля `results.real`, `results.synthetic` и `results.physical` разделены; `productAcceptance` и `physicalAcceptance` остаются `NOT_RUN`, если фактическая продуктовая приёмка не выполнялась.

## Границы безопасности

- По умолчанию выполняется только `PLAN`: продуктовые действия отсутствуют, все десять `productGates` имеют статус `NOT_RUN`, код выхода — `2`.
- `SELF_TEST` создаёт временные Git/file fixtures только под системным `%TEMP%`. Удаление разрешено только для каталога с проверенным `fixture-owner.json`, owned именем и родителем `%TEMP%`.
- Перед recursive removal повторно проверяются root, marker, existing ancestors и всё дерево. Snapshot обходит каталоги через явный stack без `Get-ChildItem -Recurse`, поэтому вложенный junction/symlink отклоняется до перехода в target.
- `OutputDirectory` обязан находиться вне обоих checkout и не пересекаться с `ProtectedPath`, DEV, Stable и session roots. Reparse point отклоняется в каждом существующем ancestor до и после `New-Item`; те же guards применяются к atomic write, recovery, snapshot, artifact и Core input paths.
- Owned reparse fixture удаляется как сам link через проверенный `[IO.Directory]::Delete`; target и sentinel читаются независимо. При сомнении cleanup останавливается и сохраняет fixture для разбора, а не следует по link.
- `PHYSICAL_PREFLIGHT` только читает hardware, Git identity, SHA-256 артефактов и snapshots защищённых путей. Он не запускает EXE, inference, компилятор, установщик, workflow, публикацию или сетевую операцию. Даже при `preflightStatus=PASS` продуктовая приёмка остаётся `NOT_RUN`, код выхода — `2`.
- Сценарий не очищает кэши, не меняет `main`, Stable/Preview, Runtime/Shader, настройки и пользовательские данные. Полный цикл RC открывается только прямой командой владельца `Готовим релиз`.
- В публикуемые отчёты нельзя помещать токены, секреты, приватные пользовательские данные и полные частные пути. Перед публикацией пути redact, а SHA-256 и идентификаторы ревизий сохранить.

## Требования и текущая граница PowerShell

- Целевая среда: Windows 10 x64, Windows PowerShell 5.1; для аппаратной приёмки — видимая AMD RX 7800 XT и установленный драйвер.
- Сценарий использует PowerShell 5.1-совместимые конструкции: `#Requires -Version 5.1`, `[ordered]`, `ConvertTo-Json`, `Get-CimInstance`, `Get-FileHash`, .NET Framework file APIs; без `??`, ternary, `&&`, `||`, `ForEach-Object -Parallel` и `-AsHashtable`.
- Static Node tests проверяют исходные контракты, но не заменяют Windows PowerShell 5.1 parser и dynamic execution. В текущем окружении `pwsh` и `powershell` отсутствуют: parser/SelfTest — `NOT_RUN`/`UNAVAILABLE`, а не PASS.
- Git с поддержкой `worktree` и `branch --show-current` нужен для `SELF_TEST`. Node.js 22 нужен только для статических контрактных тестов. Установка компонентов сценарием не выполняется.
- Windows Junction и SymbolicLink имеют отдельные `junctionStatus`, `symbolicLinkStatus` и aggregate `platformCoverage`. Linux SymbolicLink не доказывает Windows Junction; создание symlink может быть `BLOCKED` политикой Windows, и это нельзя скрывать общим fixture PASS.

## Запуск

Из корня любого из двух репозиториев:

```powershell
powershell -NoProfile -File tools/qa/drm-acceptance.ps1
```

Это `PLAN`, код выхода `2` означает `NOT_RUN`, а не ошибку парсинга. JSON выводится в stdout. Необязательный `-OutputDirectory` сохраняет отчёт вне checkout.

Безопасные повторяемые fixtures:

```powershell
powershell -NoProfile -File tools/qa/drm-acceptance.ps1 -SelfTest -Repeat 3 -OutputDirectory "$env:LOCALAPPDATA\drm-qa\self-test"
```

Код выхода `0` означает только успешное выполнение synthetic suite. Один repeat содержит 12 cases: `worktree`, `cache`, `ui`, `state`, `recovery`, `branches`, `dev-stable-isolation`, `a1-restart-contract`, `a2-build-input-contract`, `a3-release-contract`, `reparse-guards`, `zero-compilation`.

Статические контракты без PowerShell runtime:

```powershell
node --test tools/qa/drm-acceptance.static.test.mjs
```

Read-only аппаратный preflight после прямой команды владельца:

```powershell
powershell -NoProfile -File tools/qa/drm-acceptance.ps1 `
  -PhysicalPreflight `
  -OwnerCommand 'Готовим релиз' `
  -BuilderRoot 'C:\src\drmBuildManager' `
  -StudioRoot 'C:\src\drmLLMstudio' `
  -BuilderExe 'C:\acceptance\builder\drmbuildmanager.exe' `
  -StudioExe 'C:\acceptance\studio\drmLLMstudio.exe' `
  -ModelPath 'C:\acceptance\model\reference.gguf' `
  -DevDataPath 'C:\acceptance\dev-data' `
  -StableDataPath 'C:\acceptance\stable-data' `
  -SessionRoot 'C:\acceptance\dev-data\session' `
  -ProtectedPath 'C:\acceptance\cache','C:\acceptance\stable-data' `
  -OutputDirectory 'C:\acceptance\evidence'
```

`PhysicalPreflight` требует точную owner-команду, Windows 10 x64, RX 7800 XT, оба Git root, три артефакта, distinct DEV/Stable roots, session внутри DEV и минимум один `ProtectedPath`. Он фиксирует SHA-256 и digest snapshots, но не выполняет промежуточных продуктовых операций; `unchangedDuringPreflight` не доказывает сохранность после ручных шагов. Для этапа после ручных шагов нужен отдельный запуск и независимое сравнение отчётов.

Коды выхода: `0` — только успешный `SELF_TEST` с `platformCoverage` не `BLOCKED`; `1` — `FAIL`/`BLOCKED` harness/preflight; `2` — `NOT_RUN` для `PLAN` и полной продуктовой приёмки, включая успешный read-only `PHYSICAL_PREFLIGHT`.

## Адресные независимые регрессии A1–A3

Текущая матрица привязана к signed HEAD после исправлений. Предыдущие `CONFIRMED GAP` и defective SHA сохранены как история в `DEV_RC_REVIEW.md`, но помечены `STALE` и не выдаются за состояние новых HEAD. `REAL PASS` ниже означает фактически выполненный source/targeted check, не физическую приёмку и не independent approval. Авторский handoff новых HEAD ещё требует независимого review.

| ID | Exact HEAD и фактическая регрессия | Текущий REAL result | Остаток / продуктовый run |
|---|---|---|---|
| `A1-RESTART-PENDING` | Studio `39e6e9f324d1f088134b1bbf27bb3d1832f56b9a`: unexpected exit, failed running-status write, verified artifact и fresh lifecycle сохраняют pending/last-good. | `REAL PASS`: Node 41/41, включая negative status и stale artifact cases. | Windows/WebView2 safe restart `NOT_RUN`; independent review `NOT_RUN`. |
| `A1-ENDPOINT-EXACT` | Тот же A1 HEAD: canonical loopback URL и saved endpoint сверяются scheme/host/port/prefix; negative host/port/query cases. | `REAL PASS`: адресные Node tests в 41/41. | Физический Tauri/WebView2 origin `NOT_RUN`. |
| `A1-APPDATA-REPARSE` | A1/A2 source guards и общий A4 candidate: session/appdata/endpoint containment, reparse ancestors и distinct DEV/Stable roots. | `REAL PASS`: source inspection и общий static QA 24/24 на A4 candidate content; exact A4 signed HEAD фиксируется во внешнем REVIEW. | Windows junction и WebView data `NOT_RUN/UNAVAILABLE` без Windows runtime. |
| `A2-CORE-INPUT-DIGEST` | Builder `abe90a60c9472ec03e3e114d263c89ded9e3496e`: cache key из actual recipe/frontend/toolchain/target, provenance SHA отдельно; docs/metadata не invalidируют идентичные inputs. | `REAL PASS`: supplemental Rust 20/20, включая metadata reuse и changed input rejection; Windows MSVC `cargo check` PASS. | Real release cache HIT и duration `NOT_RUN`. |
| `A2-UI-NO-CORE` | Builder `abe90a60c9472ec03e3e114d263c89ded9e3496e` + Studio `39e6e9f324d1f088134b1bbf27bb3d1832f56b9a`: JS/HTML/CSS через checked bundle/HMR без Builder Rust; native/addressed changes разделены. | `REAL PASS`: Rust 20/20 и Node 41/41; Builder `compile_count` не увеличивается для Studio frontend. | Реальное окно и Instant Build `≤1 s` `NOT_RUN`. |
| `A2-STUDIO-ORIGIN` | Те же A1/A2 HEAD: `dbm-dev-contract-v2`, isolated `worktrees/<sha>`, `dbm-dev-running-v1`, monotonic generation и validated artifact/digests. | `REAL PASS`: адресный Rust v2 test и Node contract tests; publication отдельна от running/last-good. | Real A1↔Builder cross-process watch/restart `NOT_RUN`; independent interface review `NOT_RUN`. |
| `A3-INTEGRATED-SHA` | Builder `68f2162615fd421ab48737966f604e2564007503`, Studio `cf66dda01a34fbaaafbdc5542afbba67667b8d0c`: complete `baseline...source` compare, trees, all commit SHAs и pagination. | `REAL PASS`: Builder Python 30/30, Studio 24/24; negative fixture с unreviewed earlier parent отклонён. | Real GitHub API/workflow `NOT_RUN`; independent review `NOT_RUN`. |
| `A3-EVIDENCE-AUTHORSHIP` | Те же A3 HEAD: locked immutable `drm.rc-review.v1`, baseline release ID/manifest SHA, protected `vars.DRM_REVIEW_REVIEWER` и `vars.DRM_PHYSICAL_ACCEPTOR`, actor/author separation. | `REAL PASS`: negative mocks для earlier author, foreign/edited evidence, baseline/diff substitution и self-acceptance. | `trustedApiVerification=NOT_RUN`; physical acceptance `NOT_RUN`. |
| `A3-PR-PERMISSION` | Те же A3 HEAD и workflow YAML: `issues: read`, `pull-requests: read`, минимальные protected publication permissions сохранены. | `REAL PASS`: YAML parse обоих workflow sets и static workflow assertions. | Real protected workflow/publication `NOT_RUN`. |
| `A3-FROZEN-AGGREGATE` | Те же A3 HEAD: review больше не ограничен first-parent/final PR delta; complete files+commits и baseline manifest входят в evidence. | `REAL PASS`: pagination fixture 101 file и отрицательные earlier-parent/author cases в Python tests. | Независимый reviewer должен повторить полный frozen diff на integrated develop; `NOT_RUN`. |

Прежние замечания лида сохранены по ссылкам: [A1](https://github.com/dreamkinRU/drmLLMstudio/pull/576#pullrequestreview-6583739703), [A2](https://github.com/dreamkinRU/drmBuildManager/pull/112#issuecomment-8282488544), [A3 Builder](https://github.com/dreamkinRU/drmBuildManager/pull/111#pullrequestreview-6583738312), [A3 Studio](https://github.com/dreamkinRU/drmLLMstudio/pull/577#pullrequestreview-6583738457). Они относятся к старым SHA; новые HEAD не считаются одобренными до отдельного независимого REVIEW.

## Изоляция DEV и Stable

Synthetic `dev-stable-isolation` создаёт отдельные DEV/Stable/session directories, пишет только DEV `history.sqlite3`, сравнивает recursive SHA-256 Stable до/после и проверяет overlap, `..` escape и appdata reparse на Stable sentinel. Это доказательство harness guard, не продуктовой изоляции.

Для продуктового PASS required:

1. Canonical DEV session внутри отдельного DEV root; DEV и Stable roots не пересекаются в обе стороны.
2. Reparse point в session, appdata, endpoint, WebView data и их ancestors отклонён до создания директорий или запуска Host.
3. Stable SQLite/settings/cache snapshots до/после идентичны; DEV write не появляется в Stable, Stable process/data не используются как fixture.
4. Endpoint exact URL и external-origin IPC allowlist проверены на фактическом Tauri/WebView2; Stable CSP/permissions не ослаблены.
5. После safe restart настройки, активная сессия, панели, черновик и чат восстановлены только из DEV state.

## Отсутствие лишних компиляций

`Get-CompilationAudit` разделяет version probes (`rustc -vV`, `cargo --version`) и actual compile/build commands. Synthetic cases проверяют detection для C++/Rust/Cargo/CMake/MSBuild/Ninja/npm, safe Git/Node commands, warm и UI-only receipts. Отсутствующий или неверный `compilationCount` даёт `UNKNOWN` и `observedCompilationCount=null`; наблюдённая компиляция даёт `FAIL`, а не нулевой счётчик.

Для продуктового PASS нужны raw command log и receipts для unchanged warm и отдельного UI-only изменения на одинаковых входах. Cache HIT подтверждается журналом и SHA-256 EXE. Отсутствие телеметрии — `UNKNOWN`, не `0`. Runtime/Shader compile без отдельного разрешения запрещён; A4 script сам не запускает компиляторы.

## Скорость hot update и безопасного перезапуска

`performance.operations` содержит отдельные synthetic series `synthetic-hot-update`, `synthetic-safe-restart`, `synthetic-failure-recovery` и `synthetic-core-restart` с repeat, raw durations, min/median/max. `productMeasurement=false`; эти числа нельзя использовать как скорость Builder/Studio. Пустое измерение даёт `null`.

Для физической приёмки preflight задаёт schema, но не выполняет операцию:

- Hot update: не менее двух сопоставимых warm runs; UTC `sourceReceivedAt`, `applyStartedAt`, `windowReadyAt`; основная длительность `windowReadyAt-sourceReceivedAt`, отдельно build/apply. Цель A1 UI 1–2 s после получения исходников проверяется только на фактическом Windows/WebView2.
- Safe restart: UTC `restartRequestedAt`, `lastGoodClosedAt`, `newProcessHealthAckAt`, `stateRestoredAt`; длительность `stateRestoredAt-restartRequestedAt`, отдельно health ack и восстановление state. Предыдущий last-good остаётся доступным до успешного ack.
- Сравнение допустимо только при одинаковых EXE SHA-256, source/profile SHA, настройках, кэше, hardware и повторах. А2 target ≤1 s до запуска операции и A1 1–2 s UI не считаются достигнутыми по synthetic durations.

## Автоматическое восстановление после сбоя

Synthetic `recovery` выполняет fault injection до restore, убеждается, что last-good не изменился, затем моделирует partial write и interrupted journal. `Restore-BackupFile` проверяет reparse guards, копирует backup во временный файл того же каталога, сверяет SHA-256, атомарно заменяет destination и независимо читает hash. Отдельный post-replace readback fault доказывает, что replacement backup сохраняется при ошибке, а не удаляется в `finally`. Interrupted payload, original backup и journal должны остаться неизменными.

Это автоматическая проверка recovery helper, не продуктового updater. Физический gate требует controlled interruption только на disposable copy, raw log, journal/backup, штатное восстановление, независимый hash/readback и повторный запуск. Реальные пользовательские данные и Stable процесс прерывать запрещено.

## Десять gates и требуемые доказательства

| ID | Что автоматизировано в synthetic harness | Что требуется для продуктового PASS | Текущий продуктовый статус |
|---|---|---|---|
| `baseline-speed` | Repeat, Stopwatch, min/median/max и отдельные operation series | Два сопоставимых warm-журнала с одинаковыми EXE/source/profile/cache/hardware; raw timestamps | `NOT_RUN` |
| `worktree-isolation` | Временные source/worktree, dirty sentinel, независимые HEAD | Фактический отдельный worktree; исходный dirty checkout и SHA до/после без изменений | `NOT_RUN` |
| `cache-preservation` | Рекурсивные SHA-256 fixture cache и manual safe traversal | Snapshot реальных выбранных кэшей до/после; отсутствуют clean/GC/удаления и downloads | `NOT_RUN` |
| `ui-update` | Atomic `ready.json`, last-good и synthetic hot-update duration | Реальное окно Builder/Studio; смена SHA/CSS/JS; при ошибке предыдущий вид остаётся | `NOT_RUN` |
| `state-preservation` | State fixture, DEV/Stable isolation и synthetic safe-restart duration | Настройки, активная сессия, панели, черновик и чат после фактического перезапуска | `NOT_RUN` |
| `failure-recovery` | Fault injection, partial write, backup restore hash/journal readback | Контролируемое прерывание на disposable copy и штатное продуктовое восстановление | `NOT_RUN` |
| `branch-switching` | Локальные base/feature, dirty switch rejected | `develop` и доверенный `feature/*`; точные SHA до/после; история не переписана | `NOT_RUN` |
| `zero-compilation` | Positive/negative command detector, receipts и `UNKNOWN` | Warm и UI-only raw logs/receipts с нулём лишних compile и подтверждённым cache hit | `NOT_RUN` |
| `windows-rx-acceptance` | Read-only inventory Windows/GPU и hashes | Фактические Windows 10 build, RX 7800 XT/driver, Vulkan backend, GGUF/prompt, tokens/s, VRAM и ответ | `NOT_RUN` |
| `independent-review` | REVIEW schema, A1–A3 matrix и offline evidence contract | Независимый лид проверил exact HEAD, diff, команды, результаты, времена и trusted source | `NOT_RUN` |

## Ручной физический checklist

Эти шаги сценарий намеренно не имитирует. Выполнять их можно только в разрешённом RC-цикле и на отдельных тестовых данных.

1. Зафиксировать base/head SHA обоих репозиториев, EXE SHA-256, профиль, модель, prompt, версии инструментов, ОС и GPU. Выполнить два сопоставимых warm-запуска и сохранить raw logs.
2. Создать sentinel в исходном dirty checkout, открыть отдельный clean worktree и проверить независимые HEAD. После операции сверить sentinel, status и SHA исходника.
3. Снять recursive SHA-256 выбранных кэшей и Stable/DEV-данных до начала. Не выполнять clean/GC. После шагов снять повторный snapshot и объяснить каждое отличие.
4. В открытом DEV-окне проверить CSS и JS обновление на доверенной `feature/*`. Отдельно вызвать ошибку на disposable fixture и убедиться, что предыдущая полностью собранная страница не заменена частичной.
5. Заполнить тестовый черновик, чат, активную сессию и панели; безопасно перезапустить; сверить восстановленное состояние и отсутствие записи в Stable.
6. На disposable copy смоделировать прерывание после staging/backup. Сохранить raw log и payload, выполнить штатное восстановление, независимо проверить hashes и повторный запуск.
7. Переключить отдельную сессию между `develop` и доверенной `feature/*`; сверить full SHA и branch readback. Попытка dirty switch должна быть отклонена с сохранением файла.
8. На unchanged warm inputs и отдельном UI-only изменении сверить receipts и счётчики компиляции. Отсутствие статистики отмечать `UNKNOWN`, не нулём.
9. На реальной Windows 10 + RX 7800 XT выполнить разрешённый Vulkan inference с фиксированным GGUF/prompt. Записать backend, tokens/s, VRAM, длительность и завершённый ответ.
10. Для A3 получить physical evidence через trusted GitHub source с immutable ID, authorised author и независимым reviewer, exact integrated RC SHA и artifact digest. Произвольный JSON/URL не принять.
11. Передать лиду exact HEAD, diff, сырые доказательства, команды, длительности, `PASS`/`FAIL`/`BLOCKED`/`NOT_RUN` и риски. Self-acceptance, merge и publish этим сценарием не выполняются.

## Формат доказательств

Каждый продуктовый результат должен содержать `id`, `evidenceClass`, `status`, `head_sha`, `base_sha`, `startedAt`, `durationMs`, `command`, `exitCode`, `artifacts` с SHA-256 и `evidence` со ссылкой на raw log. Неизвестное время или счётчик — `null` плюс причина, не `0`. `SKIPPED` не считать `PASS`, результат другого HEAD — `STALE`, отсутствующий обязательный gate — `NOT_RUN` или `BLOCKED`.

Итоговый отчёт лиду находится в `docs/qa/DEV_RC_REVIEW.md`; exact head SHA и окончательные общие file hashes публикуются в PR и issue REVIEW для соответствующей ревизии.
