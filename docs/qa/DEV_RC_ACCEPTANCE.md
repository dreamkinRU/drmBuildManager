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

Ниже указано текущее source-inspection состояние точных PR HEAD. `CONFIRMED GAP` получено чтением кода и адресным mock/reproduction, не физическим прогоном. Synthetic fixture в A4 проверяет требуемый контракт, но **не является продуктовым тестом** и не исправляет чужой PR.

| ID | Точный объект и воспроизведение | Текущий REAL source result | Требуемое исправление и независимая регрессия | Продуктовый run |
|---|---|---|---|---|
| `A1-RESTART-PENDING` | [native.mjs#L78-L88](https://github.com/dreamkinRU/drmLLMstudio/blob/f48ae6fd5b6fb4962c592c101bd91747014ba542/apps/desktop/dev/native.mjs#L78-L88), [native.mjs#L117-L150](https://github.com/dreamkinRU/drmLLMstudio/blob/f48ae6fd5b6fb4962c592c101bd91747014ba542/apps/desktop/dev/native.mjs#L117-L150): после `markChanged(..., Core)` вызвать `finishLifecycle` с unexpected exit; `restartRequired` очищается, relaunch использует тот же `options.executable`. | `CONFIRMED GAP` на `f48ae6fd5b6fb4962c592c101bd91747014ba542` | Сохранять `pendingSha` и last-good до verified new binary SHA + health ack; unexpected exit/stale binary/missing ack не очищают pending. A4 fixture: `a1-restart-contract`. | `NOT_RUN` |
| `A1-ENDPOINT-EXACT` | [dev_window.rs#L64-L78](https://github.com/dreamkinRU/drmLLMstudio/blob/f48ae6fd5b6fb4962c592c101bd91747014ba542/apps/desktop/src-tauri/src/dev_window.rs#L64-L78) проверяет только наличие `endpoint.json`; [live.mjs#L270-L295](https://github.com/dreamkinRU/drmLLMstudio/blob/f48ae6fd5b6fb4962c592c101bd91747014ba542/apps/desktop/dev/live.mjs#L270-L295) хранит port/prefix. Подставить endpoint другого origin: Tauri не сверяет его с `--dev-url`. | `CONFIRMED GAP` | Parse и canonical validate saved endpoint, exact ordinal сравнение scheme/host/port/prefix с ожидаемым URL; negative fixtures для другого port/prefix/query/host. A4 helper: `Assert-EndpointIdentity`. | `NOT_RUN` |
| `A1-APPDATA-REPARSE` | Там же [dev_window.rs#L64-L78](https://github.com/dreamkinRU/drmLLMstudio/blob/f48ae6fd5b6fb4962c592c101bd91747014ba542/apps/desktop/src-tauri/src/dev_window.rs#L64-L78): `create_dir_all` и canonical equality выполняются без reparse/ancestor и containment checks. На Windows junction `<session>\appdata → Stable` может удовлетворять equality. Тест использует `/tmp/dev`, что не является Windows absolute path. | `CONFIRMED GAP`; Windows repro `NOT_RUN` | До создания директорий/Host отклонять reparse ancestors, требовать canonical session containment и distinct Stable roots; добавить Windows absolute path и junction negative fixtures. Проверить external-origin IPC allowlist и WebView data directory без ослабления Stable. A4 fixture: `dev-stable-isolation`. | `NOT_RUN` |
| `A2-CORE-INPUT-DIGEST` | [dev_mode.rs#L578-L588](https://github.com/dreamkinRU/drmBuildManager/blob/bfa1d972fa8c8dd7f01aadfc0917cbe06e55e836/portable-next/src/dev_mode.rs#L578-L588) включает `revision.sha` и entire tree в `core_key`; [dev_mode.rs#L598-L628](https://github.com/dreamkinRU/drmBuildManager/blob/bfa1d972fa8c8dd7f01aadfc0917cbe06e55e836/portable-next/src/dev_mode.rs#L598-L628) также требует matching provenance в receipt. Два SHA с изменением только docs при одинаковых входах дают разные ключи. | `CONFIRMED GAP` на `bfa1d972fa8c8dd7f01aadfc0917cbe06e55e836` | Cache identity = digest actual recipe + embedded frontend + toolchain/target; provenance SHA хранить отдельно. Test metadata-only reuse и changed frontend/recipe/toolchain/target rejection. A4 fixture: `a2-build-input-contract`. | `NOT_RUN` |
| `A2-UI-NO-CORE` | [dev_mode.rs#L286-L305](https://github.com/dreamkinRU/drmBuildManager/blob/bfa1d972fa8c8dd7f01aadfc0917cbe06e55e836/portable-next/src/dev_mode.rs#L286-L305) и [#L843-L908](https://github.com/dreamkinRU/drmBuildManager/blob/bfa1d972fa8c8dd7f01aadfc0917cbe06e55e836/portable-next/src/dev_mode.rs#L843-L908): HTML/JS классифицируются как `frontend-core` и запускают Core build/restart. | `CONFIRMED SCOPE LIMIT`, не complete Live DEV | Либо реализовать genuine JS/HTML hot apply без Core, либо сохранять явный partial scope. Регрессия: CSS/UI-only receipt с нулём compile, JS/HTML не выдавать за CSS hot reload. | `NOT_RUN` |
| `A2-STUDIO-ORIGIN` | [dev_mode.rs#L275-L284](https://github.com/dreamkinRU/drmBuildManager/blob/bfa1d972fa8c8dd7f01aadfc0917cbe06e55e836/portable-next/src/dev_mode.rs#L275-L284) и [#L351-L356](https://github.com/dreamkinRU/drmBuildManager/blob/bfa1d972fa8c8dd7f01aadfc0917cbe06e55e836/portable-next/src/dev_mode.rs#L351-L356): allowlist принимает только Builder; Studio отклоняется. | `CONFIRMED SCOPE LIMIT`; Studio orchestration принадлежит A1 | Не считать Builder пакет Studio orchestration. При расширении scope нужен отдельный allowlist, session identity и isolation review. | `NOT_RUN` |
| `A3-INTEGRATED-SHA` | [rc_release.py#L548-L585](https://github.com/dreamkinRU/drmBuildManager/blob/7a65031a75c2ba5761e084e72f3e68edca0c37c5/tools/release/rc_release.py#L548-L585): `head.sha == source_sha` и `review.commit_id == source_sha`. Mock merged PR с feature head A и integrated commit B: source B отклоняется, source A может принять stale feature вместо integrated candidate. Studio script byte-identical. | `CONFIRMED GAP` на Builder `7a65031a75c2ba5761e084e72f3e68edca0c37c5`, Studio `e2d4ea27854048ab6ca0758a45f8e4364a2806f7` | Bind RC к exact integrated commit; проверять merge identity, ancestry или exact tree и независимый review интегрированного SHA. Mock cases merge/squash/stale head. A4 fixture: `a3-release-contract`. | `NOT_RUN` |
| `A3-EVIDENCE-AUTHORSHIP` | [rc_release.py#L588-L606](https://github.com/dreamkinRU/drmBuildManager/blob/7a65031a75c2ba5761e084e72f3e68edca0c37c5/tools/release/rc_release.py#L588-L606): self-claimed JSON с `result=PASS`, `owner` и любым `https://github.com/` URL проходит без trusted API и проверки hardware/авторства. | `CONFIRMED P0 GAP` | Fetch immutable issue comment/artifact ID через trusted API; проверять repository, автора/независимого reviewer по policy, exact RC SHA/digest, PASS и required hardware; fail closed на API error, запретить self-acceptance. Negative mocks: чужой автор, другой SHA, digest tamper, missing source. A4 offline schema имеет `trustedApiVerification=NOT_RUN`. | `NOT_RUN` |
| `A3-PR-PERMISSION` | Builder [stable-rc-publish.yml#L75-L77](https://github.com/dreamkinRU/drmBuildManager/blob/7a65031a75c2ba5761e084e72f3e68edca0c37c5/.github/workflows/stable-rc-publish.yml#L75-L77), Studio [stable-rc-publish.yml#L74-L76](https://github.com/dreamkinRU/drmLLMstudio/blob/e2d4ea27854048ab6ca0758a45f8e4364a2806f7/.github/workflows/stable-rc-publish.yml#L74-L76): есть `contents: write` и `actions: read`, но `verify-review` вызывает PR/reviews API без `pull-requests: read`. | `CONFIRMED GAP`; private repo token может получить 403 | Добавить минимальный `pull-requests: read` и negative/mock readback; не запускать real publication. Legacy protected routes сохранить. | `NOT_RUN` |

Последние решения лида, к которым привязана матрица: [A1 review](https://github.com/dreamkinRU/drmLLMstudio/pull/576#pullrequestreview-6583739703), [A2 review](https://github.com/dreamkinRU/drmBuildManager/pull/112#issuecomment-8282488544), [A3 Builder review](https://github.com/dreamkinRU/drmBuildManager/pull/111#pullrequestreview-6583738312), [A3 Studio review](https://github.com/dreamkinRU/drmLLMstudio/pull/577#pullrequestreview-6583738457). Новые HEAD после этих комментариев требуют повторной привязки матрицы и не считаются проверенными по старому SHA.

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
