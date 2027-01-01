# REVIEW — DEV-RC A4 QA и производительность

## Проверка интеграции 1 января 2027 года

| Пакет | Проверенный SHA ветки | Включён в develop |
|---|---|---|
| Studio A1 | `54dfb82a67917f68f8dba8f61632a6d651e23007` | [#576 · 7e9afa7](https://github.com/dreamkinRU/drmLLMstudio/commit/7e9afa7c33e5d5862f632be526ddc351c0d2b1d0) |
| Builder A2 | `2200d3fcbc65362a952d07ea5bc469c2bbc5fe2e` | [#112 · 26a4549](https://github.com/dreamkinRU/drmBuildManager/commit/26a454906c8fa153b8b36943ca611c66e24b6622) |
| Studio A3 | `cc1a6567f8bbc8beb44565d4e5689f8c6b663ddd` | [#577 · f33a6a4](https://github.com/dreamkinRU/drmLLMstudio/commit/f33a6a4ecb4d58124465013857780e457d334fa4) |
| Builder A3 | `b77199c74e870d4b47fe87e1df433a2cacc41abd` | [#111 · 8a3a9b2](https://github.com/dreamkinRU/drmBuildManager/commit/8a3a9b2cef44db143f6b44e40588a546b86266a9) |

GitHub подтвердил подписи и родителей всех четырёх слияний. Проверены [Studio DEV](https://github.com/dreamkinRU/drmLLMstudio/actions/runs/53166536401) и [Builder DEV](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53166455273).

- Studio прошла 44 проверки Node и 5 изолированных тестов Rust для окна DEV. Builder прошёл 64 проверки Node.
- Временный стенд Linux выполнил 8 проверок Rust с фрагментами модулей Builder, локальным Git и тестовым окружением вместо Tauri. В межпроцессном тесте Builder запустил настоящий сервер Studio и esbuild. Три последовательные ревизии интерфейса дали разные хеши и совпадающие SHA в статусе. Изменение README сохранило счётчик публикаций равным трём. Сборок Core не было.
- Тесты Python прошли в Studio (45, включая область изменений и кэш) и Builder (32). Сверены имена заданий и шагов всех шести сценариев RC и Stable. Внешние операции с выпусками проверены на имитациях.
- Обе копии QA прошли `-SelfTest -Repeat 1` в PowerShell 7.4.19 на Linux. Отдельно проверены отказы при записи в DEV, Stable, каталог сессии, явно защищённый каталог и исходный checkout при подмене аргументов корней.
- Windows 10, Windows PowerShell 5.1, WebView2, настоящий нативный перезапуск, Vulkan и RX 7800 XT остаются `NOT_RUN`. R1 остаётся **BLOCKED**. Релизный цикл не запускался.

## Историческая передача от A4 до интеграции

Далее сохранены исходные доказательства и ограничения на момент передачи. Для текущих ревизий используются результаты выше.


- **Статус:** AUTHOR HANDOFF; QA packet и продуктовые targeted regressions обновлены. Независимое ревью, physical acceptance, merge и publish не выполнены.
- **Issue:** `dreamkinRU/drmBuildManager#109`.
- **Сессии:** исходная `WORKER-A4-34de59d4`; продолжение `WORKER-A4-QA-20270101T140155Z` ([WORKING](https://github.com/dreamkinRU/drmBuildManager/issues/109#issuecomment-8282688005)).
- **Builder base:** `58d4bbe9bd2181ab0675b2042370f14e1855bd81` (`develop`).
- **Studio base:** `0f99534a5e77c7503f289bf5e40d4527a93292b3` (`develop`).
- **START HEAD:** Builder `8013eb5222c1c3d680d7b180d6130d4dbbdae466` ([PR #110](https://github.com/dreamkinRU/drmBuildManager/pull/110)); Studio `46743314d9e85f3c8330440e166225f6cd8be4e3` ([PR #578](https://github.com/dreamkinRU/drmLLMstudio/pull/578)).
- **Новый Head SHA:** публикуется после signed commit во внешнем PR/issue REVIEW; самоссылающийся SHA здесь не подставляется.
- **Область A4:** `tools/qa/drm-acceptance.ps1`, `tools/qa/drm-acceptance.static.test.mjs`, `docs/qa/DEV_RC_ACCEPTANCE.md`, `docs/qa/DEV_RC_REVIEW.md`, `TEAM_PROTOCOL.md`, `AGENTS.md` в каждом репозитории. Продуктовые исправления A1–A3 находятся в их собственных PR, не в A4.

## Продуктовые HEAD на момент передачи

| Package | Repository / PR | Signed HEAD | GitHub signature |
|---|---|---|---|
| A1 Studio Live DEV | `dreamkinRU/drmLLMstudio#576` | `39e6e9f324d1f088134b1bbf27bb3d1832f56b9a` | `verified=true`, `reason=valid` |
| A2 Builder Live DEV | `dreamkinRU/drmBuildManager#112` | `abe90a60c9472ec03e3e114d263c89ded9e3496e` | `verified=true`, `reason=valid` |
| A3 Builder release/CI | `dreamkinRU/drmBuildManager#111` | `68f2162615fd421ab48737966f604e2564007503` | `verified=true`, `reason=valid` |
| A3 Studio release/CI | `dreamkinRU/drmLLMstudio#577` | `cf66dda01a34fbaaafbdc5542afbba67667b8d0c` | `verified=true`, `reason=valid` |

Все обновления четырёх PR-веток были normal fast-forward в существующие PR-ветки. A4 HEAD фиксируются отдельно после собственного signed push.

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
| A1 `node --test apps/desktop/dev/*.test.mjs` | REAL PASS 41/41, TAP duration 785.432 ms | Node source/mock; не Windows/WebView2 |
| A2 supplemental `cargo test --locked dev_mode::tests` | REAL PASS 20/20, test 31.51 s | supplemental harness; не полный Linux crate и не physical GUI |
| A2 Windows MSVC `cargo check --locked` | REAL PASS, Cargo 0.58 s, elapsed 0.640 s | check только; link/run NOT_RUN |
| A3 Builder `python -m unittest tests.packaging.test_rc_publication tests.packaging.test_rc_release` | REAL PASS 30/30, wall 1.234 s | offline mocks; trusted API NOT_RUN |
| A3 Studio `python -m unittest tools.engineering.test_rc_publication tools.engineering.test_rc_release` | REAL PASS 24/24, wall 1.239 s | offline mocks; trusted API NOT_RUN |
| A3 workflow YAML parse | REAL PASS в обоих репозиториях | Не execution GitHub Actions |
| Common `rc_release.py` | REAL PASS byte-identical, `cmp` | Builder/Studio common implementation |
| A4 `node --test tools/qa/drm-acceptance.static.test.mjs` | REAL PASS 24/24 в обоих репозиториях; duration exact A4 HEAD фиксируется во внешнем REVIEW | Static contracts; не PowerShell dynamic |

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
