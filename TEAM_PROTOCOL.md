# TEAM_PROTOCOL — drmLLMstudio + drmBuildManager

Общий обязательный протокол пакетов A1–A4. Файл намеренно byte-identical в обоих репозиториях. GitHub является авторитетным источником текущего SHA, PR, review и checks; этот документ не назначает новые права и не заменяет независимое ревью.

## 1. Пакеты и порядок интеграции

| Пакет | Studio | Builder | Назначение |
|---|---|---|---|
| A1 Live DEV | PR #576 | — | Trusted Studio runtime, addressed frontend/native build, safe restart и `running.json` |
| A2 Live DEV | — | PR #112 | Builder publication, input-digest cache, addressed components и consumption A1 status |
| A3 Release/CI | PR #577 | PR #111 | Immutable RC, complete frozen aggregate review, protected identities, CAS и rollback |
| A4 QA | PR #578 | PR #110 | Адресные regressions, evidence classes, acceptance matrix и этот протокол |

Порядок: сначала пара A1+A2, затем A3 в обоих репозиториях, затем A4 с матрицей на фактических HEAD. После каждого merge проверять интегрированный `develop`, а не только отдельный PR. Squash/rebase, меняющий reviewed HEAD, требует нового полного review. Нельзя интегрировать только половину интерфейса A1/A2 и считать Live DEV завершённым.

## 2. Запись, подписи и границы

- Работать в существующих PR/ветках in place. Новые замещающие PR не создавать.
- Каждый commit подписывать штатно; после push проверять GitHub `verified=true`. Локальное отсутствие `allowedSignersFile` не отключает подпись и не заменяет авторитетную GitHub-проверку.
- CAS `force=false`: только normal fast-forward push. Force-push, history rewrite, обход hooks и self-approval запрещены.
- Сохранять `main`, Stable, Shader Freeze, пользовательские данные, рабочие копии и кэши. Не выполнять clean/GC и не stage generated `portable-next/target/` или `portable-next/gen/`.
- Тяжёлый CI, самоприёмка, публикация Preview/Stable и реальный release publish этим протоколом не разрешаются.
- Loopback-only. Capability URL, токены, секреты и частные пользовательские пути не помещать в journal, PR, issue или REVIEW.

## 3. Live DEV contract v2 — A1/A2

Builder публикует уже проверенный clean worktree и атомарно пишет `ready.json`:

- `contract: "dbm-dev-contract-v2"`;
- `sourcePath: "worktrees/<40-lowercase-sha>"` — direct child session `worktrees`, без symlink/reparse ancestors и escape;
- `kind`: `frontend`, `native`, `runtime` или `metadata`;
- `changedPaths`: не более 50 validated relative paths.

Публикация меняет `published_sha` и `publication_count`, но **не** `running_sha` и не `last_good_sha`. Metadata/docs не создают ready generation и не запускают компиляцию. Runtime/Shader остаются fail-closed pending и не выдаются за buildable native.

Studio A1 читает `readyBefore.sourcePath` для fingerprint, manifest и `cwd` до и после build. Frontend JS/HTML/CSS применяется через pinned esbuild/HMR без Rust. Native changes запускают только адресный build; новый EXE запускается после cooperative close, artifact SHA-256 и fresh native lifecycle. Ошибка не очищает `restartRequired` и не заменяет last-good.

A1 атомарно пишет `running.json` mode `0600` с temp+rename:

- `schema: "dbm-dev-running-v1"`, тот же contract v2, `project`, `state`, `kind`;
- `sourceSha`, `readySha`, monotonic `generation`, `revision`;
- frontend running: `bundleSha256` и `cssSha256` после успешного esbuild digest;
- native running: contained `artifactPath` и verified `artifactSha256` только после fresh lifecycle;
- pending: sanitized `error`, без promotion.

Builder валидирует schema, exact/stale SHA, monotonic generation, digests, artifact containment и native/frontend input digest. Invalid или stale status fail-closed. Frontend status не подтверждает pending native; native status не подтверждает изменившийся frontend. Builder `compile_count` считает только реальный Builder Cargo build; A1 native compilation отдельна. V1 fixtures сохраняют прежнее поведение, но новый A1/A2 runtime использует v2.

## 4. Frozen aggregate release review — A3

Approval только final PR delta недостаточен. Независимый reviewer проверяет **весь** frozen `baseline...source` delta от предыдущего accepted Stable, включая earlier parents и все включённые commits/PRs. Compare pagination обязана запрашивать следующую страницу при полной странице; молчаливое усечение запрещено.

Доказательство — locked issue с immutable comment schema `drm.rc-review.v1`. Оно связывает:

- repository, `cycle_id`, baseline/source SHA и tree SHA;
- `baseline_release_id` и `baseline_manifest_sha256`;
- complete sorted `commit_shas`, canonical files и `diff_sha256`;
- `result: "APPROVED"`, reviewer и `reviewed_at`.

Verifier повторно получает release, manifest bytes, commits, trees и complete compare через trusted GitHub API. Для `update.json` проверяется `sourceSha`; для checksum baseline требуется matching release `target_commitish`. Comment body SHA-256, repository/URL, trusted association и `created_at == updated_at` обязательны. Negative fixture с unreviewed earlier parent и author earlier commit должен отклоняться.

`DRM_REVIEW_REVIEWER` и `DRM_PHYSICAL_ACCEPTOR` берутся только из protected repository `vars`, не из caller-supplied workflow inputs. Dispatch `github.actor` отличен от reviewer/acceptor; reviewer и acceptor не могут быть авторами любого commit полного delta. Publish повторно проверяет те же baseline release ID/manifest/CAS, source, review chain и physical evidence. Same-version repeat допускается только при exact source/version/payload и сохранённой исторической review chain.

Физическая Windows 10/WebView2, RX 7800 XT/Vulkan, real release Core build/cache hit и physical acceptance остаются отдельными gates. Source/mock PASS не закрывает их.

## 5. Доказательства и QA — A4

Каждый результат привязывается к exact `head_sha` и `base_sha` и содержит command, exit code, startedAt/durationMs, artifacts SHA-256 и raw evidence link.

- **REAL:** фактически выполненный source inspection, static или targeted test на указанном SHA; не равен продуктовой/физической приёмке.
- **SYNTHETIC:** fixture/mocks; явно не продуктовый тест и не исправляет чужой PR.
- **PHYSICAL:** фактический Windows 10 x64/WebView2 и RX 7800 XT/Vulkan run с raw log; без него `NOT_RUN`.
- **BLOCKED / UNAVAILABLE / STALE:** отдельные состояния; неизвестный счётчик или duration — `null` с причиной, не `0`.

Общие проверки: `node --test tools/qa/drm-acceptance.static.test.mjs`; целевые A1 Node tests, A2 supplemental Rust harness, A3 Python unittest и YAML parse. PowerShell/Windows dynamic выполняется только при фактически доступном runtime; иначе `NOT_RUN/UNAVAILABLE`. Instant Build `≤1 s` нельзя утверждать по synthetic durations.

R1 остаётся **BLOCKED**. Lокальные source/mock результаты не закрывают SEC-01/TRUST-01/CHAT-06. Studio cache-action failure, воспроизведённый на pristine base, считается pre-existing только при сохранённом reproduction; без нового evidence не выдается за регрессию пакета.

## 6. Независимое ревью и интеграция

Author handoff содержит exact HEAD/base, diff, commands, durations, PASS/FAIL/BLOCKED/NOT_RUN, остаточные риски и ссылки на raw evidence. Это **не** independent approval. Merge в `develop` разрешён только после независимого review фактического HEAD и применимых acceptance gates; разрешение владельца на merge не является physical/release acceptance.

После независимого approval интегрировать в порядке разделе 1, сохраняя reviewed HEAD родителем merge commit. Проверить integrated SHA, полный diff от accepted Stable, status/protected paths и отсутствие неreviewed changes. При расхождении остановить интеграцию и повторить review. Данный протокол не публикует Stable и не закрывает физические gates.
