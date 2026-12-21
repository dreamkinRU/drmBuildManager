# Release gates — 21.12.2026

Актуальное состояние — ROADMAP.md и [PR #26](https://github.com/dreamkinRU/drmBuildManager/pull/26/checks).
История прежних gates находится в Git (main 0b6df2de).

| Gate | Статус до подтверждения нового HEAD |
|---|---|
| Stable self-profile соответствует main | OPEN: опубликованный latest v0.1.2 всё ещё старый; stable не изменять |
| Windows Fast + негативные GUI-отказы | Предыдущий HEAD Fast 50781779736 PASS; новый HEAD требует fresh CI |
| Studio Production Portable | Новый pin 690bdbb2 и профиль с графом требуют полного прогона G1–G5 |
| Updater | SHA-256, согласование manifest, partial download, health acknowledgement реализованы; тесты и физический update pending |
| Реальная чистая Windows 10 | OPEN: Rust/Node provisioning, MSVC/SDK, WebView2, повторная сборка и launch |
| Vulkan/GGUF физическая проверка | OPEN: запуск на RX 7800 XT; Windows Server не заменяет |
| Подписание/SmartScreen | OPEN: текущий payload unsigned; manifest получен из того же канала, не независимая подпись |
| Сбой питания / несколько экземпляров при update | OPEN: helper rollback обрабатывает обычные ошибки, не транзакцию после прерывания ОС |
| Локальная performance | OPEN: замер холодной и повторной сборок, изменение Frontend и Worker; цель, не доказанный ускоритель |

NSIS снят решением владельца. Старый harness сохранён исторически, не gate
Portable. Preview artifact — не stable approval. Не удалять старые caches,
не merge, не повышать статус acceptance без доказательства.

Production additionally verifies the runtime worker sibling by SHA-256, runs Studio self-check and the upstream pinned CPU GGUF smoke (including resident warm reuse). Physical Vulkan / RX 7800 XT still requires the owner.
