# REVIEW — DEV-RC A4 QA и производительность

- **Статус:** AUTHOR HANDOFF; QA packet и продуктовые targeted regressions обновлены. Независимое ревью, physical acceptance, merge и publish не выполнены.
- **Issue:** `dreamkinRU/drmBuildManager#109`.
- **Сессии:** исходная `WORKER-A4-34de59d4`; продолжение `WORKER-A4-QA-20270101T140155Z` ([WORKING](https://github.com/dreamkinRU/drmBuildManager/issues/109#issuecomment-8282688005)).
- **Builder base:** `58d4bbe9bd2181ab0675b2042370f14e1855bd81` (`develop`).
- **Studio base:** `0f99534a5e77c7503f289bf5e40d4527a93292b3` (`develop`).
- **START HEAD:** Builder `8013eb5222c1c3d680d7b180d6130d4dbbdae466` ([PR #110](https://github.com/dreamkinRU/drmBuildManager/pull/110)); Studio `46743314d9e85f3c8330440e166225f6cd8be4e3` ([PR #578](https://github.com/dreamkinRU/drmLLMstudio/pull/578)).
- **Новый Head SHA:** публикуется после signed commit во внешнем PR/issue REVIEW; самоссылающийся SHA здесь не подставляется.
- **Область A4:** `tools/qa/drm-acceptance.ps1`, `tools/qa/drm-acceptance.static.test.mjs`, `docs/qa/DEV_RC_ACCEPTANCE.md`, `docs/qa/DEV_RC_REVIEW.md`, `TEAM_PROTOCOL.md`, `AGENTS.md` в каждом репозитории. Продуктовые исправления A1–A3 находятся в их собственных PR, не в A4.

## Актуальные продуктовые HEAD

| Package | Repository / PR | Signed HEAD | GitHub signature |
|---|---|---|---|
| A1 Studio Live DEV | `dreamkinRU/drmLLMstudio#576` | `5a6e2d436d4a8b8457cdb3a18b0e145be2dd4347` | `verified=true`, `reason=valid` |
| A2 Builder Live DEV | `dreamkinRU/drmBuildManager#112` | `d569325732262808f13f63a104c92b6e698882c2` | `verified=true`, `reason=valid` |
| A3 Builder release/CI | `dreamkinRU/drmBuildManager#111` | `5134fa710cee9bd69bca8101854b28cd235eca6d` | `verified=true`, `reason=valid` |
| A3 Studio release/CI | `dreamkinRU/drmLLMstudio#577` | `c3a4b0aa6dd6671ab8e05c39bf7b14c0553c606d` | `verified=true`, `reason=valid` |

Все четыре push были normal fast-forward в существующие PR-ветки. A4 HEAD фиксируются отдельно после собственного signed push.

## Прочитанные решения Team Lead

- A4: [reparse guards](https://github.com/dreamkinRU/drmBuildManager/pull/110#issuecomment-8281739809) ранее исправлены; текущий packet сохраняет nested snapshot/tree, owned cleanup и platform coverage.
- A1: [review #576](https://github.com/dreamkinRU/drmLLMstudio/pull/576#pullrequestreview-6583739703) и [pending Core comment](https://github.com/dreamkinRU/drmLLMstudio/pull/576#issuecomment-8282488072) — endpoint/appdata/IPC isolation, verified binary и safe pending.
- A2: [review #112](https://github.com/dreamkinRU/drmBuildManager/pull/112#issuecomment-8282488544) — build-input digest, genuine JS/HTML hot apply и Studio interface. Новый A2 HEAD реализует contract v2 вместе с A1; real cross-process run остаётся `NOT_RUN`.
- A3: [Builder #111](https://github.com/dreamkinRU/drmBuildManager/pull/111) и [Studio #577](https://github.com/dreamkinRU/drmLLMstudio/pull/577) — trusted evidence, exact integrated SHA, permissions и последний P0: review только final PR delta не покрывает earlier parent. Новый common `rc_release.py` требует complete frozen aggregate review.

## Изменения этого QA packet

1. Snapshot и cleanup используют manual tree traversal и отклоняют вложенные reparse points до перехода в target. Сохранены nested snapshot, root/marker/tree guards, owned link removal и Junction/SymbolicLink statuses.
2. `Assert-DataRootIsolation`, DEV/Stable/session roots, overlap/escape/reparse fixtures и Stable hash readback сохранены.
3. Synthetic A1/A2/A3 contracts сохранены с `SYNTHETIC_ONLY_NOT_A*_PRODUCT_TEST`; они не подменяют новые продуктовые targeted tests.
4. Recovery выполняет fault injection до/после atomic replace, partial write и независимый SHA-256 readback; original/replacement backup, interrupted payload и journal сохраняются при ошибке.
5. Compilation audit разделяет version probes и actual compile, `FAIL` при наблюдённой компиляции и `UNKNOWN`/`null` при отсутствующем счётчике.
6. Synthetic durations отделены от physical timestamps. Пустые измерения — `null`, не `0`; Instant Build `≤1 s` не утверждается.
7. JSON schema разделяет `results.real`, `results.synthetic`, `results.physical`; продуктовые и physical gates остаются `NOT_RUN`.
8. Добавлен общий `TEAM_PROTOCOL.md` и ссылки из обоих `AGENTS.md`: six PR, A1/A2 contract v2, A3 frozen aggregate, protected identities, CAS/подписи и independent integration.
9. QA matrix перепривязана к фактическим signed HEAD A1–A3. Старые defective SHA и expected FAIL сохранены ниже только как `STALE` history.

## Фактические targeted regressions на продуктовых HEAD

| Проверка | Результат и duration | Граница |
|---|---|---|
| A1 `node --test apps/desktop/dev/*.test.mjs` | REAL PASS 41/41, TAP duration 674.755 ms | Node source/mock; не Windows/WebView2 |
| A2 supplemental `cargo test --locked dev_mode::tests` | REAL PASS 20/20, test 30.34 s, elapsed 32.577 s | supplemental harness; не полный Linux crate и не physical GUI |
| A2 Windows MSVC `cargo check --locked` | REAL PASS, Cargo 2.68 s, elapsed 2.753 s | check только; link/run NOT_RUN |
| A3 Builder `python -m unittest tests.packaging.test_rc_publication tests.packaging.test_rc_release` | REAL PASS 30/30, wall 1.051 s | offline mocks; trusted API NOT_RUN |
| A3 Studio `python -m unittest tools.engineering.test_rc_publication tools.engineering.test_rc_release` | REAL PASS 24/24, wall 1.002 s | offline mocks; trusted API NOT_RUN |
| A3 workflow YAML parse | REAL PASS в обоих репозиториях | Не execution GitHub Actions |
| Common `rc_release.py` | REAL PASS byte-identical, `cmp` | Builder/Studio common implementation |
| A4 `node --test tools/qa/drm-acceptance.static.test.mjs` | REAL PASS 24/24: Builder TAP 151.722 ms / elapsed 0.282 s; Studio TAP 146.675 ms / elapsed 0.247 s | Static contracts; не PowerShell dynamic |

А2 v2 test явно проверяет `publication_count` отдельно от `running_sha`/`last_good_sha`, stale frontend/native status, artifact SHA-256, recovery и `compile_count == 0` для Studio publication. Это не счётчик реальной A1 native compilation; она остаётся отдельной операцией с собственным duration.

## Классы доказательств

- **REAL:** фактически выполненные source inspection и локальные static/targeted checks на указанном SHA или точно описанном A4 candidate content. REAL не равен физическому продукту и независимому approval.
- **SYNTHETIC:** fixtures/mocks и их durations. Даже успешный запуск не является физическим продуктовым тестом.
- **PHYSICAL:** фактическая Windows 10/RX 7800 XT операция. Таких запусков нет; `PHYSICAL_PREFLIGHT` только read-only inventory.
- **NOT_RUN/UNAVAILABLE/BLOCKED/STALE:** непроверенное, недоступное, заблокированное и относящееся к другому HEAD хранятся отдельно.

## Исторические reproductions — STALE

На defective HEAD ранее были подтверждены expected FAIL: A1 `f48ae6fd5b6fb4962c592c101bd91747014ba542`, A2 `bfa1d972fa8c8dd7f01aadfc0917cbe06e55e836`, A3 Builder `7a65031a75c2ba5761e084e72f3e68edca0c37c5` и Studio `e2d4ea27854048ab6ca0758a45f8e4364a2806f7`. Эти результаты не переносятся как текущие gaps на новые HEAD. Прежние static 16/16, PowerShell parser и synthetic dynamic results также остаются историей и не переиспользуются как PASS текущего diff.

## Оставшиеся gates и риски

- Независимое ревью фактических HEAD и integrated `develop` — `NOT_RUN`. Author handoff не является approval.
- Real A1↔Builder watch, HMR/native build, safe restart и recovery — `NOT_RUN`.
- PowerShell parser и `-SelfTest` — `NOT_RUN/UNAVAILABLE`: `pwsh` и `powershell` отсутствуют; runtime не устанавливался.
- Windows PowerShell 5.1, Junction/SymbolicLink, WebView2, SQLite, RX 7800 XT/Vulkan, inference и Instant Build — `NOT_RUN`.
- Real GitHub trusted API/workflow, release Core cache HIT, CAS publication и rollback — `NOT_RUN`; реальная публикация не запускалась.
- R1 остаётся **BLOCKED**; source/mock PASS не закрывает SEC-01/TRUST-01/CHAT-06.
- Studio pre-existing `test_every_desktop_cache_action_has_cold_guard` ранее воспроизведён на pristine `e2d4ea27854048ab6ca0758a45f8e4364a2806f7`; без нового reproduction не считается регрессией этого packet.
- Synthetic durations не сопоставимы с products; физические проценты ускорения не вычислялись.

## Откат

A4 откатывается revert только своих шести файлов соответствующего PR; продуктовые A1–A3 требуют отдельных revert в своих PR. Временные fixtures создаются только под `%TEMP%`. Main, Stable, Shader Freeze, кэши и пользовательские данные не изменялись. Merge и publish не выполнялись.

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
    "docs/qa/DEV_RC_REVIEW.md",
    "TEAM_PROTOCOL.md",
    "AGENTS.md"
  ],
  "commands": [
    "node --test tools/qa/drm-acceptance.static.test.mjs",
    "node --test apps/desktop/dev/*.test.mjs",
    "cargo test --locked dev_mode::tests",
    "cargo check --target x86_64-pc-windows-msvc --locked",
    "python -m unittest tests.packaging.test_rc_publication tests.packaging.test_rc_release",
    "python -m unittest tools.engineering.test_rc_publication tools.engineering.test_rc_release",
    "git diff --check",
    "cmp common QA and rc_release files"
  ],
  "results": [
    "REAL PASS A1 Node 41/41",
    "REAL PASS A2 supplemental Rust 20/20 and Windows MSVC cargo check",
    "REAL PASS A3 Builder Python 30/30 and Studio Python 24/24",
    "REAL PASS static QA 24/24 in both repositories",
    "NOT_RUN independent review, PowerShell dynamic, real cross-process and all physical gates",
    "NOT_RUN merge, publication, trusted release API and self-acceptance"
  ],
  "artifacts": [
    "https://github.com/dreamkinRU/drmBuildManager/pull/110",
    "https://github.com/dreamkinRU/drmLLMstudio/pull/578",
    "docs/qa/DEV_RC_ACCEPTANCE.md",
    "TEAM_PROTOCOL.md"
  ],
  "known_gaps": [
    "Independent lead review pending",
    "Real A1/Builder cross-process verification pending",
    "Windows PowerShell 5.1 and Junction behavior unverified",
    "Trusted physical evidence API verification pending",
    "All physical product gates pending",
    "R1 BLOCKED"
  ],
  "ownership_check": "PASS",
  "integration_readiness": "HANDOFF_READY_INDEPENDENT_REVIEW_REQUIRED"
}
```
