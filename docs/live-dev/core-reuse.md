# Builder Live DEV — повторное использование подготовленного Core

## Состояния ревизии и Core

Orchestrator разделяет четыре независимых состояния:

| Состояние | Хранилище | Смысл |
|---|---|---|
| Running Core | `running_sha`, `last_good_sha`, `last_good_key`, `last_good_native_key` | Последний Core, подтвердивший health ack; frontend-only revision не меняет эти поля |
| Prepared Core | `session.preparedCore` | Проверенный EXE, который ещё не активирован; сохраняется в `session.json` |
| Current Frontend | `current_sha` | Актуальная ревизия HTML/CSS/JS, которую нужно показать после activation или hot apply |
| Pending revision | `queue.pendingSha`, `tracked_sha` | Latest-wins очередь и последняя полученная из Git ревизия |

`PreparedCore` содержит `sourceSha` ревизии, из входов которой собран EXE, `targetSha` актуальной frontend-ревизии, полный `key`, compatibility `nativeKey` и `cacheKey` каталога receipt. Таким образом SHA исходной сборки не используется как идентификатор совместимости.

## Identity и cache lookup

Полный `key` по-прежнему включает все compile inputs, включая `index.html`, `app.js` и `style.css`. `nativeKey` исключает только эти три hot-reloadable файла; `dev-runtime.js` остаётся native input. Fingerprint также включает Rust module graph, literal includes, actual `frontendDist`, capabilities, icons, Cargo manifests/config, toolchain, target, compiler/linker flags, `RUSTC_WRAPPER` и sorted `CARGO_PROFILE_LIVE_DEV_*`/`CARGO_TARGET_*_RUSTFLAGS`/`CARGO_TARGET_*_LINKER` overrides.

Новый verified EXE публикуется атомарно в `cache/verified/<nativeKey>`. Lookup перед Cargo выполняется в порядке:

1. compatible `preparedCore` с повторной проверкой его exact `key` и `sourceSha`;
2. `verified/<nativeKey>` для target revision;
3. legacy `verified/<fullKey>` только при точном совпадении полного `key`.

Legacy catalogs не мигрируются, не удаляются и не перезаписываются. Cross-frontend reuse для старого full-key-only candidate может потребовать одну новую native-addressed сборку.

## Activation и frontend

При cache hit Cargo не запускается. Если полный `key` candidate отличается от target `key`, orchestrator строит diff `sourceSha → targetSha` и разрешает hot apply только для классифицированных CSS/JS/HTML изменений. До health ack phase остаётся `pending`, поэтому старый running Core не получает frontend несовместимой native-ревизии.

Перед activation `verify_core_candidate` заново вычисляет source и target identity, проверяет clean worktrees, full source `key`, target `nativeKey`, tree SHA, toolchain, target, receipt schema, executable containment и SHA-256 EXE. Несовпадение `nativeKey` отклоняет candidate. После health ack `running_sha`/`last_good_sha` относятся к activated target, `current_sha` остаётся текущим frontend, а `preparedCore` очищается.

Ошибка Cargo или restart не заменяет предыдущий running/last-good EXE. `RunningCore` дополнительно сохраняет `current_sha` и `preparedCore` для rollback. Verified native cache переживает потерю marker candidate; persisted `preparedCore` переживает штатный `Session::recover` и повторно проверяется перед использованием.

## Диагностика

Добавлены события `dev-event`:

- `core-reuse` — использован running или native/exact cache Core;
- `candidate-reuse` — использован prepared candidate с новым target frontend;
- `compilation-avoided` — Cargo не запускался и указана причина;
- `candidate-rejected` — кандидат отклонён с причиной, включая `nativeKey`, provenance и SHA-256.

Прежние `candidateSha` и `candidateReady` в `DevSnapshot` сохранены, но теперь вычисляются из `preparedCore.targetSha` и наличия `preparedCore`.

## Проверки текущего изменения

База: `bbbfc1ef7ef27a1d436820fe985b52201a17e952` (`origin/develop`).

- До исправления regression test на production `process_once` воспроизвёл лишнюю компиляцию на Rust A → CSS B: `compile_count` был `2` вместо `1`.
- После исправления временный Linux harness с production `dev_mode.rs`, `dev_performance.rs`, `dev_archive.rs`, реальными Git worktrees, SHA-256 и минимальными реальными Cargo fixture-сборками: **45/45 PASS**. Заменены только Tauri window/process shell; harness находился во временном `portable-next/target/` и не включается в commit.
- Rust A → CSS B → JS C: **1 Cargo**, то есть CSS B и JS C предотвратили **2 повторные компиляции**. CSS → JS → CSS после activation: **0 Cargo**.
- Queued CSS B → JS C: **1 Cargo**, `coalescedCount = 1`, промежуточный worktree B не создан.
- Rust A → Rust B: **2 необходимые Cargo-сборки**, candidate A отклонён по `nativeKey`.
- Tampered prepared EXE: reuse отклонён по SHA-256, дополнительный Cargo не запущен, предыдущий EXE сохранён.
- Потеря `preparedCore` после publication и отдельный `Session::recover`: verified candidate найден повторно без Cargo.
- Ошибка компиляции: предыдущий verified EXE остался byte-identical.
- `node --test tests/packaging/test_dev_runtime.cjs tests/packaging/test_dev_mode_ui.cjs tests/packaging/test_dev_ux_state.cjs`: **43/43 PASS**.
- `python -B tests/dev/test_live.py -v`: **3/3 PASS**; `python -B tests/dev/test_live_source.py -v`: **12/12 PASS**.
- `cargo metadata --no-deps --offline` и `git diff --check`: **PASS**.
- `node --test tools/qa/drm-acceptance.static.test.mjs`: **23/24 PASS**. Оставшийся failure — pre-existing regex assertion для неизменённых `TEAM_PROTOCOL.md` и `tools/qa/drm-acceptance.static.test.mjs`; эти файлы данным изменением не затрагиваются.

## Ограничения доказательств

**Windows NOT_RUN.** Физические Windows 10/WebView2, real product Core compilation, real restart, сохранение состояния в WebView2 и временные замеры на компьютере владельца не выполнялись. Полный product `cargo test --no-run` остановился в `glib-sys` из-за отсутствующего системного `pkg-config`; это **BLOCKED**, не PASS. Harness и fixture-результаты не являются физической приёмкой и не измеряют медиану инкрементальной компиляции.

Финальная activation повторно вычисляет source/target identity, поэтому cross-revision reuse может добавить probes `rustc`/`cargo`; их физическая стоимость здесь не измерялась. Studio A1 contract v2, Stable, RC, Release CI, Runtime/Shader и Shader Freeze не изменялись.
