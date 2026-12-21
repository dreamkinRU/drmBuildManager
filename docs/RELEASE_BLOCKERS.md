# Release gates — 21.12.2026

Актуальное состояние — ROADMAP.md и [PR #26](https://github.com/dreamkinRU/drmBuildManager/pull/26/checks).
История прежних gates находится в Git (main 0b6df2de).

| Gate | Фактический статус на CI HEAD `034056d2` |
|---|---|
| Stable self-profile соответствует main | OPEN: опубликованный latest v0.1.2 всё ещё старый; stable не изменять |
| Windows Fast + негативные GUI-отказы | PASS: #50798663996, 38 Rust tests, два реальных WebView2 отказа, positive GUI, dirty worktree |
| Studio Production Portable | PASS CI: #50798664006, Studio pin 690bdbb2, G1–G5, sidecar SHA256, self-check, CPU GGUF smoke и warm reuse; не физический Windows 10 |
| Updater | SHA-256, согласование manifest, partial download, health acknowledgement реализованы; контрактные тесты PASS; v0.1.3 пользовательский FAIL (Stable старее); v0.1.4 кандидат исправляет выбор канала; Preview разрешён, проверка сети и физический update pending |
| Реальная чистая Windows 10 | OPEN: Rust/Node provisioning, MSVC/SDK, WebView2, повторная сборка и launch |
| Vulkan/GGUF физическая проверка | OPEN: запуск на RX 7800 XT; Windows Server не заменяет |
| Подписание/SmartScreen | OPEN: текущий payload unsigned; manifest получен из того же канала, не независимая подпись |
| Сбой питания / несколько экземпляров при update | OPEN: helper rollback обрабатывает обычные ошибки, не транзакцию после прерывания ОС |
| Локальная performance | PARTIAL: cold Studio GUI профиль 1050688 мс; repeat option SKIPPED, warm / инвалидация на физическом Windows 10 не измерены |

NSIS снят решением владельца. Старый harness сохранён исторически, не gate
Portable. Preview artifact — не stable approval. Не удалять старые caches,
не merge, не повышать статус acceptance без доказательства.

Production additionally verifies the runtime worker sibling by SHA-256, runs Studio self-check and the upstream pinned CPU GGUF smoke (including resident warm reuse). Physical Vulkan / RX 7800 XT still requires the owner.

## Доказательства одного HEAD

- Fast: https://github.com/dreamkinRU/drmBuildManager/actions/runs/50798663996
- Production: https://github.com/dreamkinRU/drmBuildManager/actions/runs/50798664006
- Артефакты: native-regression-evidence `17437390563`; studio-production-evidence `17438625784`; accepted-builder-portable `17439140813`; builder-preview-update-034056d2 `17438119925`.
- Production log: 13 шагов сборки Studio = 1050688 мс, 312 Cargo downloads; после установки Node 22.23.5 и MSVC bootstrap PASS. CPU GGUF: `installed_cpu_gguf=1 streaming_fragments=1 stop_ack=1 sqlite_reopen=1 generations=2 warm_model_reuse=1`.
- В Fast Rust: 38 PASS, 0 FAIL. Независимая физическая проверка не выполнялась.
- Владелец разрешил публикацию v0.1.4 Preview после CI; stable/latest и main не изменять; Draft сохранять.
