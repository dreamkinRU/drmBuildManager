# Release gates — обновлено 23.12.2026

Актуальное состояние — ROADMAP.md. 23.12.2026: PR #33 влит в `main`
(merge-коммит `993f8ec`) — journaled power-loss recovery и multi-instance
update lock закрывает gate update recovery. Fast CI green на main:
run 51410746880.

| Gate | Актуальное состояние (23.12.2026) |
|---|---|
| Stable self-profile соответствует main | **CLOSED 22.12.2026**: `latest` = v0.1.7 (sourceSha `af45ecb`), опубликован владельцем вручную; read-back: SHA-256 всех ассетов совпали с `update.json`, self-профиль → `refs/remotes/origin/main` |
| Windows Fast + негативные GUI-отказы | PASS: #50813471584 на последнем тестовом HEAD; опубликованный product SHA: #50807600207 (40/40 Rust tests); main Fast green: run 51410746880 |
| Studio Production Portable | PASS CI: #50813471613, Studio pin 690bdbb2, G1–G5; опубликованный product SHA: #50807600187; не физический Windows 10 |
| Updater | PASS CI #50813478491: настоящий v0.1.3 → v0.1.4 через кнопку и сеть, единственный изменённый EXE, SHA-256, новый PID, health-ack, settings/projects/logs сохранены, повторная проверка без скачивания, Stable → Preview fallback. Отдельный helper-тест PASS. Preview опубликован; физический Windows 10 pending. |
| Реальная чистая Windows 10 | v0.1.6 physical Rust/Node provisioning PASS (186 s), LLVM/Vulkan cache hit. FAIL subsequent Cargo +toolchain on standalone; cl.exe missing from PATH. v0.1.7 candidate fixes mode detection and MSVC activation/diagnostics; physical compilation and launch **CLOSED 22.12.2026** (свидетельство владельца: Studio собрана и запущена через билдер v0.1.7 на физической Windows 10, pin 690bdbb2) |
| Vulkan/GGUF физическая проверка | **CLOSED 22.12.2026 (owner evidence)**: Studio v0.1.12, RX 7800 XT, VULKAN, Qwen2.5 Coder 14B Instruct, 25.58 t/s, VRAM 10.50/15.98 GiB, завершённый ответ. Скриншот в чате; SHA Studio не установлен. |
| Подписание/SmartScreen | **DESCOPE для личного использования по решению владельца**: UNSIGNED; SmartScreen может предупреждать; manifest из того же канала не является независимой подписью. |
| Сбой питания / несколько экземпляров при update | **CLOSED 23.12.2026 (PR #33)**: write-ahead journal (staging/started/backup/apply/committed/rolled-back), atomic apply через verified .new + rename, boot-time recovery, exclusive .app-update.lock. Тесты: [update-recovery-tests.ps1](../../tests/native/update-recovery-tests.ps1), [update-channel-contract-tests.ps1](../../tests/packaging/update-channel-contract-tests.ps1). Fast CI: [run 51397229882](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51397229882), [run 51410746880](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51410746880) (main). |
| Локальная performance | **CLOSED 23.12.2026 (архивные доказательства)**: [run 51313710317](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51313710317), artifact `studio-production-evidence`: `studio-cache.json` target_hit=true, gui_seconds=46.02, cargo_downloaded=0; `repeat-benchmark.json` first=46.02s → repeat=32.18s. Холодный профиль: [run 51399780072](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51399780072) (main, 1075.06 с). |

NSIS снят решением владельца. Старый harness сохранён исторически, не gate
Portable. Preview artifact — не stable approval. Не удалять старые caches,
не merge, не повышать статус acceptance без доказательства.

Production additionally verifies the runtime worker sibling by SHA-256, runs Studio self-check and the upstream pinned CPU GGUF smoke (including resident warm reuse). Physical Vulkan / RX 7800 XT accepted by owner on 22.12.2026; no repeat required. Power-loss recovery and multi-instance update lock accepted via PR #33 on 23.12.2026 (journaled recovery, Fast CI run 51410746880).

## Последний подтверждённый Preview и физический блокер

- v0.1.5 (`7f7fa2957d419157ed69ad05122984db52f0e379`): Fast #50830935868, Production #50830935936, publish #50835186729, read-back #50835456455 — PASS.
- Физическая Windows 10, 19:06:24–19:06:32: `tar.exe: Can't initialize filter; unable to run program "xz -d -qq"`. Rust скачан, компиляция не началась. v0.1.6 не считается принятой до CI и повторного запуска владельцем.

- v0.1.6 (`99eca4d21a890e7d2adf4a58c997523166bb564b`): Fast #50843013340, Production #50843013306, publish/read-back/update #50845706447 — PASS. Owner's 19:29–19:32 log proves gzip provisioning PASS; Cargo `+1.100.1` is rejected by standalone binary and MSVC cl.exe was not in PATH. v0.1.7 candidate adds exact standalone Cargo execution and native MSVC activation regression tests.

## История доказательств (предыдущий продукт и тестовый стенд)

- Product SHA `3acf7ecad0e62ec7bb2e31bf0b01337871ab6aeb`: Fast https://github.com/dreamkinRU/drmBuildManager/actions/runs/50807600207, Production https://github.com/dreamkinRU/drmBuildManager/actions/runs/50807600187
- Test harness HEAD `6f8db78b30db2667a33f814995dddbff1e491a3f`: Fast https://github.com/dreamkinRU/drmBuildManager/actions/runs/50813471584, Production https://github.com/dreamkinRU/drmBuildManager/actions/runs/50813471613, network test https://github.com/dreamkinRU/drmBuildManager/actions/runs/50813478491
- Evidence artifact: https://github.com/dreamkinRU/drmBuildManager/actions/runs/50813478491/artifacts/17441534221
- Артефакты: native-regression-evidence `17437390563`; studio-production-evidence `17438625784`; accepted-builder-portable `17439140813`; builder-preview-update-034056d2 `17438119925`.
- Production log: 13 шагов сборки Studio = 1050688 мс, 312 Cargo downloads; после установки Node 22.23.5 и MSVC bootstrap PASS. CPU GGUF: `installed_cpu_gguf=1 streaming_fragments=1 stop_ack=1 sqlite_reopen=1 generations=2 warm_model_reuse=1`.
- Опубликованный продукт Fast: 40/40 Rust tests PASS. Сетевой test harness и
  повторный Production PASS. Независимая физическая Windows 10 не выполнялась.
- Владелец разрешил публикацию v0.1.4 Preview после CI; stable/latest и main не изменять; Draft сохранять.
