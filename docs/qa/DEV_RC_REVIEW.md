# REVIEW — DEV-RC A4 QA и производительность

- **Статус:** REVIEW; изменения по замечанию лида внесены, независимая приёмка и merge не выполнены.
- **Issue:** `dreamkinRU/drmBuildManager#109`.
- **Сессия:** `WORKER-A4-34de59d4`.
- **Builder base:** `58d4bbe9bd2181ab0675b2042370f14e1855bd81` (`develop`).
- **Studio base:** `0f99534a5e77c7503f289bf5e40d4527a93292b3` (`develop`).
- **Head SHA:** точные значения публикуются в соответствующем Draft PR и issue REVIEW для коммитов, содержащих этот файл; самоссылающийся SHA здесь не подставляется.
- **Область:** только четыре QA файла `tools/qa/drm-acceptance.ps1`, `tools/qa/drm-acceptance.static.test.mjs`, `docs/qa/DEV_RC_ACCEPTANCE.md`, `docs/qa/DEV_RC_REVIEW.md` в каждом репозитории.
- **Ownership:** [Builder CLAIM](https://github.com/dreamkinRU/drmBuildManager/issues/109#issuecomment-8280856141), [Studio CLAIM](https://github.com/dreamkinRU/drmLLMstudio/issues/508#issuecomment-8280856547). Продуктовый код, workflows и чужие тесты не изменялись.
- **Lead review:** [CHANGES REQUESTED для PR #110](https://github.com/dreamkinRU/drmBuildManager/pull/110#issuecomment-8281739809).

## Исправления по замечанию лида

- Добавлена root-down проверка reparse point в каждом существующем ancestor для `OutputDirectory`, atomic write, snapshot и artifact paths. Проверка выполняется до и после `New-Item`.
- `OutputDirectory` отклоняется при любом пересечении с `ProtectedPath`, включая nonexistent child под junction.
- `Remove-Fixture` проверяет root и `fixture-owner.json` на reparse point до чтения marker и повторно перед recursive removal.
- Добавлен dynamic `reparse-guards` fixture для ancestor junction, `ProtectedPath`, root и marker junction с sentinel readback и очисткой только внутри owned temp root.
- Dynamic прогон обнаружил отдельный defect `File.Replace(..., $null)` на Unix. Исправлен на уникальный backup file с проверкой path и cleanup только собственных temporary/backup файлов; повторный прогон PASS.

## Фактический baseline

Первичные измерения выполнены последовательно в Linux sandbox; это не Windows 10, не RX 7800 XT и не продуктовая приёмка. `wallMs` — время внешней обёртки, включая запуск runtime.

| Проверка | Команда | Результат | Время |
|---|---|---|---:|
| Builder live source | `python -B tests/dev/test_live_source.py -v` | PASS, 12/12 | wall 14286.065 ms |
| Builder live viewer | `python -B tests/dev/test_live.py -v` | PASS, 3/3 | wall 257.773 ms |
| Builder UI | `node --test tools/dev/builder_ui.test.mjs` | PASS, 3/3 | wall 443.963 ms |
| Studio live, первично | `node --test apps/desktop/dev/live.test.mjs` | BLOCKED: `esbuild` и `node_modules` отсутствовали | wall 254.685 ms |
| Studio dependencies | `npm ci --prefix apps/desktop --ignore-scripts --no-audit --no-fund` | PASS, 10 packages за 2 s; lockfile не изменён | около 2 s |
| Studio live, после locked install | `node --test apps/desktop/dev/live.test.mjs` | PASS, 5/5; Node duration 386.010 ms | wall 490.891 ms |
| Studio live TypeScript | `node apps/desktop/node_modules/typescript/bin/tsc -p apps/desktop/dev/tsconfig.json --noEmit` | PASS | wall 1431.266 ms |

## Проверки исправленного harness

| Проверка | Результат | Граница |
|---|---|---|
| `node --test tools/qa/drm-acceptance.static.test.mjs` | PASS 16/16 в Builder и Studio; Studio wall 254.666 ms | Статические контракты, не продуктовая приёмка |
| PowerShell parser | PASS 6099 tokens, 0 errors в обоих репозиториях; Studio wall 409.680 ms | PowerShell 7.7.1 Core Linux invariant, не Windows PowerShell 5.1 |
| Builder `-SelfTest -Repeat 3` | PASS 24/24 cases; wall 14768.704 ms | Synthetic fixtures; `productAcceptance=NOT_RUN` |
| Builder synthetic baseline | durations 5208.870/4463.853/4228.241 ms; min 4228.241, median 4463.853, max 5208.870 ms | Не скорость продукта, компиляции или inference |
| Studio `-SelfTest -Repeat 1` | PASS 8/8 cases; wall 5932.708 ms | Повторная проверка identical script; продуктовый gate NOT_RUN |
| `reparse-guards` | PASS во всех dynamic runs: ancestor, `ProtectedPath`, root и marker rejected; sentinels сохранены | На Linux используется SymbolicLink; Windows Junction остаётся NOT_RUN |
| `PLAN` | Expected exit 2, `status=NOT_RUN`, 10/10 `productGates=NOT_RUN` | Dry-run, не ошибка и не PASS |
| Negative preflight/output | Missing owner command → exit 1; output inside checkout и overlap `ProtectedPath` → exit 1 без создания файлов | Негативные integration checks PASS |
| Report output | JSON report создан вне checkout, 13027 bytes; readback PASS | Локальный path не публикуется |
| `node --check`, Markdown links, JSON REPORT, `git diff --check` | PASS | Проверки файлов, не продукта |
| Studio `scope_gate.py` | PASS local `small` route и `verify_lightweight` | `full=false/class=small/dod=lite`; тяжёлый CI NOT_RUN |
| Windows PowerShell 5.1, Windows 10 + RX 7800 XT, UI, inference, recovery, compile counters | NOT_RUN | Штатная целевая среда и оборудование отсутствуют |
| Тяжёлый CI, Runtime/Shader compile, publish, merge | NOT_RUN | Не разрешено и не запускалось |

PowerShell 7.7.1 установлен только во временный sandbox-каталог после явного разрешения. Официальный `powershell-7.7.1-linux-x64.tar.gz` проверен по release SHA-256 `a65a8c81e51dbc4d4f492c737b0a0c635444107748bfb470b04819932dde79eb`. Из-за отсутствия ICU использован штатный .NET invariant-globalization режим; это ограничение среды зафиксировано, не скрыто и не считается Windows compatibility proof.

## Состояние десяти шагов

| Шаг | Статус | Фактический результат и остаток |
|---|---|---|
| 1. Baseline скорости | PARTIAL | Builder и Studio targeted baseline измерены; synthetic min/median/max получены; продуктовый warm baseline NOT_RUN |
| 2. Изоляция worktree | PARTIAL | Worktree и reparse fixtures PASS 3/3 на Builder и 1/1 на Studio; продуктовый worktree NOT_RUN |
| 3. Сохранность кэшей | PARTIAL | SHA-256 cache fixture PASS; реальные кэши не очищались, продуктовый snapshot NOT_RUN |
| 4. Обновление UI | PARTIAL | Atomic ready/last-good fixture PASS; реальное окно NOT_RUN |
| 5. Сохранение состояния | PARTIAL | State fixture PASS; реальный перезапуск, SQLite и настройки NOT_RUN |
| 6. Восстановление после сбоя | PARTIAL | Backup/recovery fixture PASS; фактическое прерывание и восстановление NOT_RUN |
| 7. Переключение веток | PARTIAL | Base/feature и dirty rejection fixture PASS; продуктовые develop/feature NOT_RUN |
| 8. Отсутствие лишней компиляции | PARTIAL | Command-log guard PASS, product commands не выполнялись; реальные receipts и compile counters NOT_RUN |
| 9. Единый Windows 10 + RX 7800 XT сценарий | PARTIAL | Parser и dynamic fixtures PASS на PowerShell 7.7.1 Linux; Windows 5.1/Junction/RX 7800 XT NOT_RUN |
| 10. Независимый отчёт лиду | PARTIAL | Замечание CHANGES REQUESTED исправлено и проверено; финальное независимое ревью NOT_RUN |

`PARTIAL` не является продуктовым PASS и не закрывает issue. Все физические и продуктовые gates остаются `NOT_RUN`.

## Studio signing

После изменения diff штатный `git commit` повторён с обязательной подписью и снова отклонён: `error: commit signing was rejected with HTTP 403`. `gh api user` при этом возвращает `dreamkinRU`. Подпись не отключалась, unsigned commit и API-обход не использовались. Studio staged diff сохранён; commit и Draft PR не созданы. Обновлённый patch и его SHA-256 публикуются в issue REVIEW отдельно от этого файла, чтобы отчёт не содержал самоссылающийся hash.

## Риски

- PowerShell 7.7.1 Core Linux invariant не доказывает совместимость с Windows PowerShell 5.1; необходим фактический прогон на Windows 10.
- Linux SymbolicLink fixture не доказывает поведение Windows Junction; соответствующий gate остаётся NOT_RUN.
- Synthetic fixtures доказывают поведение harness, не продуктовые worktree/UI/SQLite/cache/inference свойства.
- `PHYSICAL_PREFLIGHT` читает snapshots подряд без продуктовой операции между ними; его `unchangedDuringPreflight` нельзя переносить на ручной checklist.
- Baseline разных ОС и runtime не сопоставим с Windows 10/RX 7800 XT; проценты ускорения продукта не вычислялись.
- Studio signing остаётся внешним блокером; переданный patch требует штатного ревью и подписания лида.

## Откат

Удалить только четыре новых QA файла из соответствующего PR; продуктовые файлы не затрагиваются. Временные runtime, зависимости и отчёты находятся вне tracked source и не требуют отката продукта. Merge, publish и изменения кэшей не выполнялись.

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
    "npm ci --prefix apps/desktop --ignore-scripts --no-audit --no-fund",
    "node --test apps/desktop/dev/live.test.mjs",
    "node apps/desktop/node_modules/typescript/bin/tsc -p apps/desktop/dev/tsconfig.json --noEmit",
    "node --test tools/qa/drm-acceptance.static.test.mjs",
    "pwsh -NoProfile -File tools/qa/drm-acceptance.ps1 -SelfTest -Repeat 3",
    "pwsh -NoProfile -File tools/qa/drm-acceptance.ps1",
    "scope_gate.py classify_paths/verify_lightweight (small)",
    "git diff --check"
  ],
  "results": [
    "PASS Builder baseline 12/12, 3/3, 3/3",
    "PASS Studio live 5/5 and TypeScript after locked npm ci",
    "PASS static QA contracts 16/16 in both repositories",
    "PASS PowerShell parser 6099 tokens and 0 errors",
    "PASS Builder dynamic fixtures 24/24 and Studio 8/8",
    "PASS reparse ancestor, ProtectedPath, root and marker guards",
    "PASS PLAN and negative owner/output integration checks",
    "BLOCKED Studio commit signing HTTP 403 after changed diff",
    "NOT_RUN Windows PowerShell 5.1, Junction and all physical product gates"
  ],
  "artifacts": [
    "tools/qa/drm-acceptance.ps1",
    "docs/qa/DEV_RC_ACCEPTANCE.md",
    "https://github.com/dreamkinRU/drmBuildManager/pull/110"
  ],
  "known_gaps": [
    "Studio signing restoration pending",
    "Windows PowerShell 5.1 and Junction behavior unverified",
    "Independent lead review pending",
    "All physical product gates pending"
  ],
  "ownership_check": "PASS"
}
```
