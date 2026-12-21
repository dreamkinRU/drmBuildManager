# Рабочие пакеты

Актуальные приоритеты — ROADMAP.md. История deliverables #2–#4 сохранена в
Git main 0b6df2de. Issue #5 остаётся открытым, пока engine/acceptance не приняты;
отдельный .NET CLI и NSIS исключены из текущего обязательного Portable MVP.

| Пакет | Состояние кандидата |
|---|---|
| Release Correction | v0.1.3, отдельный Preview artifact и opt-in канал; stable latest неизменен |
| Reliable Engine | manifest/receipt и отдельная проверка launch; regression CI pending |
| Local Build Graph | три группы, Fast/Production, shared target cache сохранён; performance proof pending |
| Toolchain | version probes, Rust/Node preparation; clean Windows pending |
| Product Acceptance | Fast и Production нового HEAD + физическая Windows 10; не подтверждено |

Владение: MASTER интегрирует. Независимые workers только по запуску владельца.
Не переносить старые статусы PR #1 в актуальную очередь, не выдавать предыдущий
Fast PASS за новый HEAD.
