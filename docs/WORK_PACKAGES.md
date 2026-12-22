# Рабочие пакеты

Актуальные приоритеты — ROADMAP.md. История deliverables #2–#4 сохранена в
Git main 0b6df2de. Issue #5 остаётся открытым, пока engine/acceptance не приняты;
отдельный .NET CLI и NSIS исключены из текущего обязательного Portable MVP.

| Пакет | Состояние кандидата |
|---|---|
| Release Correction | v0.1.4 Preview опубликован (product SHA 3acf7eca); стабильный latest v0.1.2 без изменений; network acceptance PASS #50813478491 |
| Reliable Engine | manifest/receipt и отдельная проверка launch; Fast #50798663996 PASS |
| Local Build Graph | три группы, Fast/Production, shared target cache сохранён; G1–G5 Production #50798664006 PASS; warm benchmark pending |
| Toolchain | version probes, Rust/Node preparation; MSVC bootstrap CI PASS; clean Windows 10 pending |
| Product Acceptance | Fast/Production + реальный Preview update PASS в Windows CI; физическая Windows 10 и Vulkan RX 7800 XT остаются OPEN |

Владение: MASTER интегрирует. Независимые workers только по запуску владельца.
Не переносить старые статусы PR #1 в актуальную очередь, не выдавать предыдущий
Fast PASS за новый HEAD.
