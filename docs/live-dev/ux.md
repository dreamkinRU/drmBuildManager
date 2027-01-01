# Live DEV UX — контракт интерфейса Builder

Документ фиксирует пользовательский контракт Live DEV frontend (область `portable-next/ui/**`) и требования к backend, которые frontend ожидает от Rust-движка. Изменения backend выходят за область владения frontend-агента и требуют согласования с Team Lead.

## 1. Сохранение и восстановление состояния интерфейса

### 1.1. Триггер сохранения

Состояние интерфейса сохраняется в `sessionStorage` **перед** навигацией `window.location.assign('?dev=<sha>')` при применении JS/HTML-bundle. CSS in-place обновление страницу не перезагружает и состояние не требует.

Ключ: `dbm.dev.ui-state.v1` (изолирован от Stable; Stable использует `localStorage` ключи `dbm.*` без префикса `dev`).

### 1.2. Состав сохраняемого состояния

| Поле |Источник | Восстановление |
|---|---|---|
| `devBranch` | поле ввода ветки | значение input |
| `devNativeExe` | путь к Studio EXE | значение input (локальный путь, не секрет) |
| `workspace` | несохранённый ввод пути проекта | значение input |
| `activeWorkspace` | выбранный проект | повторный `loadProject` |
| `selectedProfile` | профиль сборки | восстановление после `refreshProfiles` |
| `projectSearch` | фильтр проектов | значение input |
| `revisionChoice` | выбранная ревизия | значение select |
| `remoteTarget` / `remoteWorkspace` | проверенная цель GitHub | восстановление в память |
| `advancedVersionsOpen` | `<details>` | свойство `open` |
| `revisionHistoryOpen` | `<details>` | свойство `open` |
| `localChangesOpen` | `<details>` | свойство `open` |
| `devChangesOpen` | `<details>` | свойство `open` |
| `scrollDetails` | прокрутка журнала | `scrollTop` |
| `scrollOverviewEvents` | прокрутка обзора | `scrollTop` |
| `scrollBuildLiveLog` | прокрутка живого вывода | `scrollTop` |
| `scrollDevEvents` | прокрутка событий DEV | `scrollTop` |
| `scrollPage` | прокрутка страницы | `scrollTo` |
| `journalEntries` | журнал (до 200 записей) | слияние без дубликатов |
| `lastResult` | результат операции | переменная |
| `buildStartedAt` / `buildFinishedAt` | времена сборки | переменные |
| `stepTimings` | тайминги шагов (до 40) | переменная |
| `buildCacheEvidence` | счётчики кэша | переменная |
| `devOperationMs` | отклик команды DEV | переменная |

### 1.3. Очистка состояния

Сохранённое состояние удаляется из `sessionStorage` после успешного восстановления (`clearPersistedDevUiState()`), чтобы не применяться повторно при следующем штатном запуске.

### 1.4. Изоляция от Stable

- DEV-состояние хранится только в `sessionStorage` (живёт до закрытия вкладки).
- Stable-настройки в `localStorage` не перезаписываются.
- Секреты, токены и capability URL не сохраняются.

## 2. Журнал операций

### 2.1. Хранение

Журнал хранится в массиве `journalEntries` (до 300 записей) и дублируется в `sessionStorage` под ключом `dbm.dev.journal.v1` при сохранении UI-состояния.

### 2.2. Дедупликация

- Последовательные идентичные сообщения без явной метки времени подавляются.
- Сообщения опроса вида `Отслеживание GitHub · интервал N с · последняя проверка UNIX <ts>` **не записываются** в журнал (фильтр `isRepetitivePollMessage`).
- События DEV дедуплицируются по ключу `[timestamp, kind, message]` через `devSeenEvents`.

### 2.3. Восстановление

При инициализации записи из сохранённого состояния сливаются с текущим журналом без дубликатов (совпадение по `time` + `message`).

## 3. Компактная панель Live DEV

Элемент `#devCompactBar` — фиксированная панель внизу окна, видимая при активном DEV независимо от прокрутки.

Отображает: состояние (локализованная фаза), короткий SHA (12 символов), ветку, время последней проверки GitHub.

Цветовая индикация фазы:
- `ready` — зелёный (актуально)
- `building`/`updating`/`restarting`/`starting` — оранжевый (в процессе)
- `pending` — жёлтый (ожидание)
- `failed` — красный (ошибка)

## 4. Локализация фаз

| Backend `phase` | Отображаемый текст |
|---|---|
| `stable` | Стабильный режим |
| `starting` | Запуск DEV |
| `updating` | Обнаружены изменения · загрузка |
| `building` | Компиляция |
| `restarting` | Ожидание безопасного перезапуска |
| `ready` | Актуально |
| `pending` | Ожидание |
| `failed` | Ошибка |
| `stopped` | Остановлен |

## 5. Уведомление об обновлении

При смене SHA между опросами показывается `#devUpdateNotice` (автоскрытие через 8 с): фаза, новый SHA, предыдущий SHA, до 10 изменённых путей.

## 6. Защита от прерывания операций

Перезагрузка frontend для JS/HTML-bundle **не выполняется**, если:
- идёт Stable-сборка (`building`), операция (`busy`), обновление (`updating`/`appUpdating`) или запущено приложение (`appRunning`);
- фаза DEV не `ready` (например, `building` или `restarting` — native-операция в процессе).

Failed SHA не повторяется (`window.__DBM_DEV_FAILED_SHA__`), новый SHA разрешён (PR #130).

## 7. Контракт backend (ожидания frontend)

Frontend ожидает от `dev_status` (`DevSnapshot`) следующие поля, уже реализованные в `portable-next/src/dev_mode.rs`:

- `phase` — одно из значений таблицы в разделе 4;
- `operation` — строка; паттерн `UNIX <seconds>` в конце интерпретируется как время последней проверки GitHub и отображается локализованно;
- `sha`, `runningSha`, `publishedSha`, `remoteSha` — ревизии;
- `branch`, `commitDate`, `version` — метаданные ревизии;
- `classification`, `cacheHit`, `compileCount`, `publicationCount` — классификация и счётчики;
- `changedPaths` — до 50 путей для уведомления;
- `lastDurationMs` — длительность последней операции (реальное измерение, не оценка);
- `events` — журнал событий с `timestamp` (Unix seconds), `kind`, `message`, `durationMs`;
- `recovery` — текст ошибки восстановления;
- `canReturnStable`, `endpointUrl`, `actions`.

### 7.1. Возможные расширения backend (требуют согласования)

Если Team Lead подтверждает необходимость, frontend готов отображать:

- `phaseProgress: {current, total}` — явный прогресс этапа (сейчас прогресс не выдумывается);
- `waitReason: string` — машинно читаемая причина ожидания безопасного перезапуска;
- `availableSha` — отдельное поле доступной (ещё не загруженной) ревизии; сейчас используется `remoteSha`.

Эти поля **не обязательны** для текущей версии frontend и не должны блокировать выпуск.

## 8. Границы

- CSP не ослабляется: все обновления проходят через проверенные `dev_frontend_asset` / `dev_frontend_bundle` / `dev_frontend_javascript`.
- Rust-движок, Cargo, workflows и Studio не изменяются этим пакетом.
- Физический Windows/WebView2 run остаётся NOT_RUN; проверки — node --check и node --test.
