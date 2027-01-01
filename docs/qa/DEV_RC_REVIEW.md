# REVIEW — DEV-RC A4 QA и производительность

- **Статус:** REVIEW; обновлённый QA packet подготовлен, независимая приёмка лида и merge не выполнены. Продуктовые A1/A2/A3 замечания остаются открытыми.
- **Issue:** `dreamkinRU/drmBuildManager#109`.
- **Сессии:** исходная `WORKER-A4-34de59d4`; продолжение `WORKER-A4-QA-20270101T140155Z` ([WORKING](https://github.com/dreamkinRU/drmBuildManager/issues/109#issuecomment-8282688005)).
- **Builder base:** `58d4bbe9bd2181ab0675b2042370f14e1855bd81` (`develop`).
- **Studio base:** `0f99534a5e77c7503f289bf5e40d4527a93292b3` (`develop`).
- **START HEAD:** Builder `8013eb5222c1c3d680d7b180d6130d4dbbdae466` ([PR #110](https://github.com/dreamkinRU/drmBuildManager/pull/110)); Studio `46743314d9e85f3c8330440e166225f6cd8be4e3` ([PR #578](https://github.com/dreamkinRU/drmLLMstudio/pull/578)).
- **Новый Head SHA:** публикуется после signed commit во внешнем PR/issue REVIEW; самоссылающийся SHA здесь не подставляется.
- **Область:** только четыре QA файла `tools/qa/drm-acceptance.ps1`, `tools/qa/drm-acceptance.static.test.mjs`, `docs/qa/DEV_RC_ACCEPTANCE.md`, `docs/qa/DEV_RC_REVIEW.md` в каждом репозитории. Продуктовый код, workflows и тесты других агентов не изменялись.

## Прочитанные решения Team Lead

- A4: [первое замечание reparse guards](https://github.com/dreamkinRU/drmBuildManager/pull/110#issuecomment-8281739809) ранее исправлено; текущий пакет расширяет защиту на вложенные snapshot/tree и разделяет platform coverage.
- A1: [review #576](https://github.com/dreamkinRU/drmLLMstudio/pull/576#pullrequestreview-6583739703) — appdata reparse/containment, endpoint, IPC/WebView isolation; предыдущий [comment](https://github.com/dreamkinRU/drmLLMstudio/pull/576#issuecomment-8282488072) — pending Core revision и verified binary.
- A2: [review #112](https://github.com/dreamkinRU/drmBuildManager/pull/112#issuecomment-8282488544) — build-input digest вместо entire revision SHA/tree; HTML/JS Core rebuild и Studio origin остаются explicit scope limits.
- A3: [Builder review #111](https://github.com/dreamkinRU/drmBuildManager/pull/111#pullrequestreview-6583738312) и [Studio review #577](https://github.com/dreamkinRU/drmLLMstudio/pull/577#pullrequestreview-6583738457) — trusted physical evidence, fail closed и negative mocks; предыдущие [Builder](https://github.com/dreamkinRU/drmBuildManager/pull/111#issuecomment-8282427385) и [Studio](https://github.com/dreamkinRU/drmLLMstudio/pull/577#issuecomment-8282426907) comments — integrated SHA и `pull-requests: read`.

## Изменения этого QA packet

1. Snapshot и cleanup используют manual tree traversal и отклоняют вложенные reparse points до перехода в target. Добавлены nested snapshot, root/marker/tree guards, owned link removal и отдельные Junction/SymbolicLink statuses.
2. Добавлены `Assert-DataRootIsolation`, обязательные для physical preflight DEV/Stable/session roots, overlap/escape/reparse fixtures и Stable hash readback.
3. Добавлены synthetic A1 pending-restart/exact-endpoint, A2 build-input digest и A3 integrated-SHA/physical-evidence contracts. Каждый содержит `SYNTHETIC_ONLY_NOT_A*_PRODUCT_TEST`; A3 дополнительно содержит `trustedApiVerification=NOT_RUN`.
4. Recovery теперь выполняет fault injection до и после atomic replace, partial write и независимый SHA-256 readback; original/replacement backup, interrupted payload и journal сохраняются при ошибке.
5. Compilation audit получил positive/negative commands, warm/UI-only receipts, `FAIL` при наблюдённой компиляции и `UNKNOWN`/`null` при отсутствующем счётчике.
6. Добавлены отдельные synthetic duration series для hot update, safe restart, recovery и Core restart, а также physical timestamp schema. Пустые измерения — `null`, не `0`.
7. JSON schema 1.1 разделяет `results.real`, `results.synthetic`, `results.physical`; продуктовые gates и physical acceptance остаются отдельными `NOT_RUN`.

## Дефекты для Team Lead — точный handoff

Полная матрица с прямыми ссылками находится в [DEV_RC_ACCEPTANCE.md](DEV_RC_ACCEPTANCE.md#адресные-независимые-регрессии-a1a2a3). Ниже краткие воспроизведения и предлагаемые исправления; продуктовые файлы намеренно не edit.

| Scope | Точное место и воспроизведение | Предлагаемое исправление |
|---|---|---|
| A1 restart | `apps/desktop/dev/native.mjs:78-88,117-150` на `f48ae6fd5b6fb4962c592c101bd91747014ba542`: `markChanged(Core)` → unexpected `finishLifecycle` очищает `restartRequired`; relaunch использует прежний `options.executable`. | Хранить pending target SHA до verified new binary SHA + health ack; unexpected exit, stale binary и missing ack сохраняют pending и last-good. |
| A1 endpoint/appdata | `apps/desktop/src-tauri/src/dev_window.rs:64-78`: endpoint проверяется только на наличие; `create_dir_all` + canonical equality не отклоняют junction appdata → Stable. Тест `:121,131` использует `/tmp/dev`. | Exact saved URL comparison; reparse ancestor rejection до создания директорий, canonical containment и distinct Stable roots; Windows absolute/junction fixtures и фактический IPC/WebView review. |
| A2 cache | `portable-next/src/dev_mode.rs:578-628` на `bfa1d972fa8c8dd7f01aadfc0917cbe06e55e836`: metadata-only commit меняет `revision.sha/tree`, поэтому `core_key` и receipt provenance invalidируют иначе идентичный Core input. | Digest actual recipe + embedded frontend + toolchain/target как cache identity; provenance SHA отдельно. Tests metadata-only reuse и changed input rejection. |
| A2 scope | `portable-next/src/dev_mode.rs:286-305,843-908`: HTML/JS → `frontend-core` → Core build/restart; `:275-284,351-356` отклоняет Studio origin. | Сохранять explicit partial scope либо реализовать отдельно genuine hot apply и Studio orchestration с новым security review; не заявлять complete Live DEV. |
| A3 integrated review | `tools/release/rc_release.py:548-585` (Studio: `tools/engineering/rc_release.py`, byte-identical): merged PR feature A → integrated B; source B отклоняется по `head.sha`, source A может принять stale feature. | RC source = exact integrated commit; merge identity + ancestry/exact tree + independent integrated-SHA review; merge/squash/stale mocks. |
| A3 physical evidence | `rc_release.py:588-606`: self-claimed JSON с PASS, owner string и любым GitHub URL принимается без trusted source и required hardware. | Trusted API по immutable ID; repository/author/independent reviewer policy, exact RC SHA/digest, Windows/RX/Vulkan где применимо, fail closed и negative mocks. |
| A3 workflow | Builder `.github/workflows/stable-rc-publish.yml:75-77`; Studio `:74-76`: нет `pull-requests: read` при PR/reviews API call. | Добавить минимальный `pull-requests: read` и mock/readback проверку; real publication не запускать, legacy routes сохранить. |

## Классы доказательств

- **REAL:** фактически выполненные source inspection и локальные статические/targeted проверки на указанном SHA. REAL source finding не равен физическому продукту.
- **SYNTHETIC:** все новые A1/A2/A3 state/filesystem/mock fixtures и их durations. Даже успешный запуск не является тестом продуктового кода A1/A2/A3.
- **PHYSICAL:** фактическая Windows 10/RX 7800 XT продуктовая операция. Таких запусков в этой сессии нет; `PHYSICAL_PREFLIGHT` только REAL read-only inventory и не заполняет `results.physical`.
- **NOT_RUN/UNAVAILABLE/BLOCKED/STALE:** непроверенное, недоступное, заблокированное и относящееся к другому HEAD хранятся отдельно. Предыдущие успешные прогоны не повторялись без нового diff или дефекта.

## Проверки текущей ревизии

| Проверка | Результат | Граница |
|---|---|---|
| `node --test tools/qa/drm-acceptance.static.test.mjs` | REAL PASS 23/23: Builder wall 329.093 ms, Studio wall 323.663 ms | Static contracts; не PowerShell dynamic и не продуктовый PASS |
| `node --check tools/qa/drm-acceptance.static.test.mjs` | REAL PASS в обоих репозиториях | Syntax check |
| `git diff --check`, secret scan, JSON REPORT readback | REAL PASS в обоих репозиториях; PS delimiters PASS, 1586 lines | File checks; delimiters не заменяют PowerShell parser |
| Byte identity четырёх общих файлов Builder/Studio | REAL PASS 4/4, `cmp` | PS1 SHA-256 `ffe96978…f1ca`; test `9d297cbf…e3704`; acceptance `0f8cb4c1…e4b`; review hash публикуется внешне |
| Независимый A1 Node reproduction | Ожидаемый продуктовый FAIL 2/2, wall 261.152 ms; reproduction подтверждён | REAL targeted mock против fetched `f48ae6f…`; pending очищается, продуктовый файл не изменён |
| Независимый A2 source contract | Ожидаемый продуктовый FAIL 3/3, wall 122.897 ms; reproduction подтверждён | REAL source contract против fetched `bfa1d97…`; Cargo/Rust execution NOT_RUN |
| Независимый A3 Python mock reproduction | Ожидаемый продуктовый FAIL 4/4 (3 failures + 1 error), wall 165.908 ms | REAL targeted mock против fetched `7a65031…`; integrated/stale/evidence/permissions подтверждены, network/publication не использовались |
| PowerShell parser и `-SelfTest` | NOT_RUN / UNAVAILABLE | `pwsh` и `powershell` отсутствуют; runtime не устанавливался |
| Windows PowerShell 5.1, Junction/SymbolicLink, Windows 10/RX 7800 XT | NOT_RUN | Требуется целевая физическая среда |
| Продуктовые regression runs на исправленных HEAD | NOT_RUN | Текущие independent reproductions дали expected FAIL; исправленные HEAD ещё не представлены, тяжёлый CI запрещён |
| Физическая приёмка, inference, UI, recovery, compile counters | NOT_RUN | Не запускалась по owner-инструкции |
| Merge, publish, Runtime/Shader compile, self-acceptance | NOT_RUN | Не разрешено и не выполнялось |

## Исторические результаты — STALE для нового diff

На START HEAD ранее были REAL static 16/16, PowerShell 7.7.1 Linux parser и synthetic dynamic fixtures. Они сохранены в истории PR, но не переносятся как PASS на изменённый script. Ранее измеренные Builder/Studio targeted baseline также остаются историческими; повторный прогон неизменного продуктового кода не выполнялся. Studio signing ранее был восстановлен штатным signed commit `46743314d9e85f3c8330440e166225f6cd8be4e3`; старый HTTP 403 больше не считается текущим blocker.

## Риски

- Static source contracts не доказывают синтаксис Windows PowerShell 5.1 и динамическое поведение .NET Framework/Windows.
- Synthetic A1/A2/A3 contracts описывают требуемое поведение и негативные входы, но не исполняют продуктовые модули и не закрывают CHANGES REQUESTED.
- Offline `Assert-PhysicalEvidenceContract` проверяет schema только; trusted GitHub authorship/API verification остаётся `NOT_RUN`.
- Manual tree traversal уменьшает риск follow reparse point, но не заменяет Windows junction/symlink tests и гонки filesystem objects.
- Synthetic durations не сопоставимы с продуктовыми hot-update/restart targets; физические проценты ускорения не вычислялись.
- Любой новый HEAD A1/A2/A3 делает текущую source matrix исторической до повторной привязки.

## Откат

Удалить или revert только четыре QA файла соответствующего PR; продуктовые файлы не затрагиваются. Временные fixtures создаются только под `%TEMP%` и не требуют отката Main, Stable, кэшей или пользовательских данных. Merge и publish не выполнялись.

## Machine-readable REPORT

```json
{
  "task_id": "drmBuildManager#109",
  "worker_id": "WORKER-A4-QA-20270101T140155Z",
  "base_sha": {
    "drmBuildManager": "58d4bbe9bd2181ab0675b2042370f14e1855bd81",
    "drmLLMstudio": "0f99534a5e77c7503f289bf5e40d4527a93292b3"
  },
  "start_head_sha": {
    "drmBuildManager": "8013eb5222c1c3d680d7b180d6130d4dbbdae466",
    "drmLLMstudio": "46743314d9e85f3c8330440e166225f6cd8be4e3"
  },
  "head_sha": "external://signed-pr/head",
  "changed_paths": [
    "tools/qa/drm-acceptance.ps1",
    "tools/qa/drm-acceptance.static.test.mjs",
    "docs/qa/DEV_RC_ACCEPTANCE.md",
    "docs/qa/DEV_RC_REVIEW.md"
  ],
  "commands": [
    "node --test tools/qa/drm-acceptance.static.test.mjs",
    "node --check tools/qa/drm-acceptance.static.test.mjs",
    "git diff --check",
    "cmp four common QA files in Builder and Studio",
    "independent temporary A1 Node and A2/A3 Python targeted mocks against fetched exact HEAD"
  ],
  "results": [
    "REAL PASS static QA contracts 23/23 in both repositories",
    "REAL PASS node syntax, diff, secret, JSON and 4/4 common-file identity checks",
    "EXPECTED PRODUCT FAIL reproduced: A1 2/2, A2 source 3/3, A3 4/4",
    "NOT_RUN PowerShell parser and dynamic SelfTest: runtime unavailable",
    "NOT_RUN Windows PowerShell 5.1, Junction and all physical product gates"
  ],
  "artifacts": [
    "https://github.com/dreamkinRU/drmBuildManager/pull/110",
    "https://github.com/dreamkinRU/drmLLMstudio/pull/578",
    "docs/qa/DEV_RC_ACCEPTANCE.md"
  ],
  "known_gaps": [
    "Independent lead review pending",
    "Product A1/A2/A3 CHANGES REQUESTED remain open",
    "Windows PowerShell 5.1 and Junction behavior unverified",
    "Trusted physical evidence API verification pending",
    "All physical product gates pending"
  ],
  "ownership_check": "PASS",
  "integration_readiness": "REVIEW_ONLY_NOT_READY_FOR_MERGE"
}
```
