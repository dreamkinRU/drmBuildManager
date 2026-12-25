# Release gates — 25.12.2026

Stable и Preview v0.1.18 опубликованы. Активных блокеров обязательного MVP по [ROADMAP.md](../ROADMAP.md) нет.

| Gate | Состояние |
|---|---|
| Stable / Preview | CLOSED: v0.1.18, SHA-256 4/4 между каналами |
| Windows Fast | PASS на принятом HEAD |
| Studio Production Portable | PASS на принятом HEAD |
| Updater | CLOSED: сетевой переход 0.1.17 → 0.1.18, перезапуск, сохранение данных |
| Физическая Windows 10 | CLOSED: свидетельство владельца, сборка и запуск Studio ранее подтверждены |
| Vulkan/GGUF | CLOSED 22.12.2026: свидетельство владельца, RX 7800 XT, Studio v0.1.12; точный SHA Studio не установлен |
| Подписание/SmartScreen | DESCOPE для личного использования: UNSIGNED; SHA-256 не заменяет независимую подпись |
| Сбой питания / несколько экземпляров при update | CLOSED: PR #33, journaled recovery, exclusive update lock |
| Performance | CLOSED в границах MVP: Smart Skip 3/3, 3198 мс на HEAD 83bb2097 |
| Zero Rebuild Delivery | CLOSED: доставка принятого артефакта без повторной компиляции |

Принятый HEAD `d635ced4`, squash merge `7b2011c6`, [PR #43](https://github.com/dreamkinRU/drmBuildManager/pull/43). [Fast](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51780327817), [Production](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51780327875), [Release-only](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51782877258), [Stable Promotion](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51789469016) — PASS.

Физическая приёмка v0.1.18: [свидетельство владельца](https://github.com/dreamkinRU/drmBuildManager/pull/43#issuecomment-8066819748).

Ограничение: реальный сетевой rollback инфраструктуры Stable Promotion не проверен; изолированная локальная регрессия не является сетевой приёмкой. NSIS исключён решением владельца. Не повторять закрытые проверки без нового дефекта или изменения соответствующего контракта.

Performance: [Production 51768625992](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51768625992) PASS; [подробности](PERFORMANCE.md). Измерения CI не являются измерениями на компьютере владельца.

## История доказательств

Старые версии, ошибки подготовки Rust/MSVC, ссылки на тесты и артефакты сохранены в [неизменяемом историческом снимке](https://github.com/dreamkinRU/drmBuildManager/blob/1793345d69acd6451acc95f295581d1ef0b1c283/docs/RELEASE_BLOCKERS.md). Они не являются текущими блокерами.
