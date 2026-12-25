# Рабочие пакеты

## Актуальное состояние — 25.12.2026

Stable и Preview v0.1.18 опубликованы и приняты. Источник текущих приоритетов — [ROADMAP.md](../ROADMAP.md).

| Пакет | Состояние |
|---|---|
| Release Correction | CLOSED: оба канала v0.1.18, SHA-256 4/4, доставка без пересборки |
| Reliable Engine | CLOSED: manifest/receipt, проверка запуска, негативные GUI-сценарии |
| Local Build Graph | CLOSED: Frontend/Worker/Desktop, Smart Skip 3/3, проверка SHA-256 |
| Toolchain | CLOSED в границах MVP: подготовка инструментов, физическая сборка Windows 10 |
| Product Acceptance | CLOSED: физическая приёмка владельцем, Vulkan/GGUF принят ранее |
| Issue #5 | DESCOPE: отдельный CLI не требуется |

Принятый HEAD `d635ced4`, squash merge `7b2011c6`, [PR #43](https://github.com/dreamkinRU/drmBuildManager/pull/43). [Fast](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51780327817), [Production](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51780327875), [Release-only](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51782877258), [Stable Promotion](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51789469016) — PASS.

Измерения Smart Skip и ограничения — [PERFORMANCE.md](PERFORMANCE.md). Реальный сетевой rollback инфраструктуры не проверен; локальная регрессия не заменяет сетевую. Подписание исключено из личного MVP решением владельца. NSIS и отдельный .NET CLI не входят в обязательный Portable MVP.

Новые пакеты определяются новым требованием или воспроизводимым дефектом. MASTER интегрирует; независимые workers только по запуску владельца. Не повторять закрытые проверки и не переносить PASS на другой HEAD.

## История

Предыдущие состояния пакетов сохранены в [снимке до актуализации](https://github.com/dreamkinRU/drmBuildManager/blob/1793345d69acd6451acc95f295581d1ef0b1c283/docs/WORK_PACKAGES.md); история deliverables #2–#4 — Git main 0b6df2de.
