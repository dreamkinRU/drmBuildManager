# REVIEW — DEV-RC A4 QA и производительность

- **Статус:** REVIEW; независимая приёмка лида не выполнена.
- **Issue:** `dreamkinRU/drmBuildManager#109`.
- **Сессия:** `WORKER-A4-34de59d4`.
- **Builder base:** `58d4bbe9bd2181ab0675b2042370f14e1855bd81` (`develop`).
- **Studio base:** `0f99534a5e77c7503f289bf5e40d4527a93292b3` (`develop`).
- **Head SHA:** точное значение публикуется в соответствующем Draft PR и issue REVIEW для коммита, содержащего этот файл; самоссылающийся SHA здесь не подставляется.
- **Область:** только четыре новых файла `tools/qa/drm-acceptance.ps1`, `tools/qa/drm-acceptance.static.test.mjs`, `docs/qa/DEV_RC_ACCEPTANCE.md`, `docs/qa/DEV_RC_REVIEW.md` в каждом репозитории.
- **Ownership:** [Builder CLAIM/readback](https://github.com/dreamkinRU/drmBuildManager/issues/109#issuecomment-8280856141), [Studio CLAIM/readback](https://github.com/dreamkinRU/drmLLMstudio/issues/508#issuecomment-8280856547). Пересечений с активными A1/A2 путями не обнаружено; продуктовый код, workflows и чужие тесты не изменялись.

## Фактический baseline до изменений

Измерения выполнены последовательно в Linux sandbox; это не Windows 10, не RX 7800 XT и не продуктовая приёмка. `durationMs` — wall time обёртки `subprocess.run`, включая запуск runtime.

| Проверка | Команда | Результат | durationMs |
|---|---|---|---:|
| Builder live source | `python -B tests/dev/test_live_source.py -v` | PASS, 12/12; внутренний отчёт 14.041 s | 14286.065 |
| Builder live viewer | `python -B tests/dev/test_live.py -v` | PASS, 3/3 | 257.773 |
| Builder UI | `node --test tools/dev/builder_ui.test.mjs` | PASS, 3/3 | 443.963 |
| Studio live | `node --test apps/desktop/dev/live.test.mjs` | BLOCKED: `ERR_MODULE_NOT_FOUND`, пакет `esbuild` отсутствует; `apps/desktop/node_modules` отсутствует | 254.685 |

Studio baseline не классифицирован как продуктовый FAIL: тест не дошёл до выполнения из-за отсутствующей зависимости. `npm ci` и установка runtime не запускались. Сырые логи сохранены вне Git только для этой сессии; локальные sandbox paths не используются как публикуемые доказательства.

## Проверки нового harness

| Проверка | Результат | Граница |
|---|---|---|
| `node --test tools/qa/drm-acceptance.static.test.mjs` | PASS, 13/13; Builder 241.153 ms, Studio 263.941 ms | Статические контракты, не PowerShell parser |
| `node --check tools/qa/drm-acceptance.static.test.mjs` | PASS в обоих репозиториях | Синтаксис Node-теста |
| Balanced PowerShell delimiters/quoted strings | PASS | Локальная лексическая проверка, не замена parser |
| PowerShell parser и `-SelfTest -Repeat 3` | NOT_RUN | В sandbox отсутствуют `pwsh` и `powershell`; установка дополнительного runtime запрещена |
| `git diff --check` | PASS в обоих репозиториях | Проверка diff, не продукта |
| Studio `scope_gate.py` | PASS local classify и `verify_lightweight`: без labels `full=true/class=full/dod=standard`; с существующим `small` `full=false/class=small/dod=lite`, sensitive=false | Lightweight checks PASS для четырёх путей, включая architecture/IPC contracts; Draft PR будет использовать `small`; тяжёлый CI NOT_RUN |
| Windows 10 + RX 7800 XT, UI, inference, recovery, compile counters | NOT_RUN | Оборудование и фактический запуск отсутствуют |
| Тяжёлый CI, Runtime/Shader compile, publish, merge | NOT_RUN | Отдельное разрешение не выдано |

## Состояние десяти шагов

| Шаг | Статус | Фактический результат и остаток |
|---|---|---|
| 1. Baseline скорости | PARTIAL | Builder baseline измерен; Studio BLOCKED на отсутствующем `esbuild`; synthetic baseline сценария требует PowerShell; продуктовый warm baseline NOT_RUN |
| 2. Изоляция worktree | NOT_RUN | Fixture реализован; динамический PowerShell прогон и продуктовый worktree NOT_RUN |
| 3. Сохранность кэшей | NOT_RUN | SHA-256 fixture реализован; реальные кэши не трогались, продуктовый snapshot NOT_RUN |
| 4. Обновление UI | NOT_RUN | Atomic ready/last-good fixture реализован; реальное окно NOT_RUN |
| 5. Сохранение состояния | NOT_RUN | State fixture реализован; реальный перезапуск и SQLite/настройки NOT_RUN |
| 6. Восстановление после сбоя | NOT_RUN | Backup/recovery fixture реализован; фактическое прерывание и восстановление NOT_RUN |
| 7. Переключение веток | NOT_RUN | Локальный Git fixture реализован; продуктовые develop/feature NOT_RUN |
| 8. Отсутствие лишней компиляции | NOT_RUN | Command-log guard реализован; реальные receipts и compile counters NOT_RUN; компиляция не запускалась |
| 9. Единый Windows 10 + RX 7800 XT сценарий | PARTIAL | `drm-acceptance.ps1`, PLAN/SELF_TEST/PHYSICAL_PREFLIGHT и checklist подготовлены; parser, self-test и аппаратная приёмка NOT_RUN |
| 10. Независимый отчёт лиду | PARTIAL | REVIEW и machine-readable report подготовлены; независимое ревью NOT_RUN |

`PARTIAL` здесь не является продуктовым PASS и не закрывает issue. Все непроверенные физические действия остаются `NOT_RUN`.

## Риски

- Статические Node-тесты не заменяют parser Windows PowerShell 5.1 и динамический `-SelfTest`; необходим фактический прогон на Windows 10.
- Synthetic fixtures доказывают только поведение harness, не продуктовые worktree/UI/SQLite/cache/inference свойства.
- `PHYSICAL_PREFLIGHT` читает snapshots подряд без продуктовой операции между ними; его `unchangedDuringPreflight` нельзя переносить на ручной checklist.
- Baseline разных ОС и runtime не сопоставим с Windows 10/RX 7800 XT; проценты ускорения не вычислялись.
- Отсутствующий `esbuild` блокирует существующий Studio live baseline; установка зависимостей требует отдельного разрешения и не скрыта этим отчётом.

## Откат

Удалить только четыре новых QA файла из соответствующего PR; продуктовые файлы не затрагиваются. Сгенерированные отчёты хранятся вне checkout и не требуют отката продукта. Merge, publish и изменения кэшей не выполнялись.

## Machine-readable REPORT

```json
{
  "task_id": "drmBuildManager#109",
  "worker_id": "WORKER-A4-34de59d4",
  "base_sha": {
    "drmBuildManager": "58d4bbe9bd2181ab0675b2042370f14e1855bd81",
    "drmLLMstudio": "0f99534a5e77c7503f289bf5e40d4527a93292b3"
  },
  "head_sha": "external://draft-pr/head",
  "changed_paths": [
    "tools/qa/drm-acceptance.ps1",
    "tools/qa/drm-acceptance.static.test.mjs",
    "docs/qa/DEV_RC_ACCEPTANCE.md",
    "docs/qa/DEV_RC_REVIEW.md"
  ],
  "commands": [
    "python -B tests/dev/test_live_source.py -v",
    "python -B tests/dev/test_live.py -v",
    "node --test tools/dev/builder_ui.test.mjs",
    "node --test apps/desktop/dev/live.test.mjs",
    "node --test tools/qa/drm-acceptance.static.test.mjs",
    "node --check tools/qa/drm-acceptance.static.test.mjs",
    "scope_gate.py classify_paths/verify_lightweight (small, four QA paths)",
    "git diff --check"
  ],
  "results": [
    "PASS Builder 12/12, 3/3, 3/3",
    "BLOCKED Studio live: missing esbuild",
    "PASS static QA contracts 13/13 in both repositories",
    "PASS Node syntax, delimiter balance and git diff checks",
    "PASS Studio small route and lightweight architecture/IPC checks",
    "NOT_RUN PowerShell parser and dynamic self-test",
    "NOT_RUN physical Windows 10/RX 7800 XT acceptance"
  ],
  "artifacts": [
    "tools/qa/drm-acceptance.ps1",
    "docs/qa/DEV_RC_ACCEPTANCE.md"
  ],
  "known_gaps": [
    "PowerShell runtime unavailable",
    "Studio baseline dependency esbuild unavailable",
    "Independent lead review pending",
    "All physical product gates pending"
  ],
  "ownership_check": "PASS"
}
```
