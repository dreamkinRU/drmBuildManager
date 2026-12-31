# drmBuildManager — Product First

## 31.12.2026 — опубликован Preview v0.1.39

[Preview v0.1.39](https://github.com/dreamkinRU/drmBuildManager/releases/tag/preview) доступен через кнопку обновления. [Stable v0.1.38](https://github.com/dreamkinRU/drmBuildManager/releases/tag/latest) сохранён. [Публикация Stable](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52785683505) прошла успешно, [#96](https://github.com/dreamkinRU/drmBuildManager/issues/96) закрыта.

- В main вошли [#100](https://github.com/dreamkinRU/drmBuildManager/pull/100) и [#101](https://github.com/dreamkinRU/drmBuildManager/pull/101). Ревизия [e087a67f](https://github.com/dreamkinRU/drmBuildManager/commit/e087a67f38c68389a6b1c325e729d55772ed6e7a) добавляет повторные попытки загрузки Runtime при временных сетевых ошибках и ускоряет проверку кэша, Git и SHA-256.
- [Fast](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52851242905) прошёл 101 тест Rust, [Native](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52851243021) прошёл 6 заданий, [Main Fast](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52906170091) завершён успешно. [Studio Production](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52851242998) пропущен.
- [Protected Preview](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52907498769) прошёл без повторной компиляции. [Резервная копия](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52907498769/artifacts/18306046763) сохранена, пробное восстановление успешно. SHA-256 проверены для всех четырёх файлов каждого канала.
- [Windows CI](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52907498769/artifacts/18306625819) подтвердил обнаружение Preview из Stable v0.1.38 настоящей кнопкой, отмену и последующее согласие. Обновился только EXE. Перезапуск успешен, настройки, проекты и журналы сохранены, повторного предложения нет.
- SHA-256 EXE `79308d6fe5be27a2fe471dba1d5916fd48c05fd7a1e1f055f455da8c998a3769`. SHA-256 публичного update.json `a8fb4f922e2309404e05c21a2ab3c49e30244e1df1d3f697e69b7aeb20ad297a`.
- По [#51](https://github.com/dreamkinRU/drmBuildManager/issues/51) четыре повторных запуска в Windows CI заняли 1,120–1,419 с от нажатия до окна. Следующий шаг — физическая проверка Preview v0.1.39 на Windows 10 владельца. Задачи #51 и #45 остаются открытыми.

## История — 30.12.2026 (Preview v0.1.38)

**Builder Preview v0.1.38 — PUBLISHED / DELIVERY PASS; физическая сборка Studio — PASS со второй попытки (подтверждение владельца; первая попытка FAIL: TLS handshake timeout). Полная приёмка по отдельным критериям не подтверждена. Stable v0.1.29 остаётся неизменным.** Состояние до публикации Stable v0.1.38.

- [PR #95](https://github.com/dreamkinRU/drmBuildManager/pull/95) MERGED 30.12.2026, точный HEAD и main `f8847d4cb8218007b994b905838743c4a1f6ff1c`. Объединены #93/#94/#95; Source Guard, Git status/path protection, Cargo cache-key и регрессии. [Fast 52743123585](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52743123585) PASS, [Local Modular Graph 52743123528](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52743123528) PASS; Studio Production 52743123559 SKIPPED (не PASS).
- [Protected Preview delivery 52755673478](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52755673478) PASS, attempt 1; read-only preflight и publish job PASS, recovery job SKIPPED (нет ошибки для отката). Immutable recovery bundle 18243161555, delivery evidence 18242844132. В публикации использован проверенный Fast artifact, `zero rebuild`; релизный manifest содержит исходный HEAD. [Preview release](https://github.com/dreamkinRU/drmBuildManager/releases/tag/preview) опубликован.
- Preview: EXE SHA-256 `d8253202ddad6f7c3cdb515cf7bbc64179c0626ab56d2c624cf010e025e485e8`; `update.json` SHA-256 `13d930d5c0936514a4cf75c4bd72edf59fb8746e6596ddb7e44628b4d32e1b94`. Профили: Builder `f11e7d65ba306ef9fffe45bb61310525c5a3c787e1ef82e874b88960a5f0aeda`, Studio `6223f31204a651bf1f92e835176e95ce6c83fd61c21a621a3669869161b2e60d`. Локальный физический запуск владельца Builder v0.1.38 сообщил тот же EXE SHA.
- Физический Windows 10 лог владельца 30.12: Studio v0.1.45 source `3c1030e4f9ddd49ea03af3c980ed192d826f4169`, GitHub и локальная копия совпали, npm ci и Visual tests PASS (94+12+16), Frontend PASS. На шаге 4/15 `python -I __DBM_RELEASE_038_RUNTIME__` после ~100 сек произошёл `urllib.error.URLError` / TLS handshake timeout при материализации pinned Runtime. Сборка завершилась FAIL; native start и полный граф NOT_RUN. Причина конкретного URL/сетевого окружения и наличие неполного asset требуют отдельной диагностики; не заявлять ошибку shader/compiler. Это результат именно первой попытки. Кэш и файлы не очищать, прежний рабочий набор не заменять.
- Повторная физическая сборка: владелец 30.12.2026 подтвердил: «со второй попытки я собрал нормальную актуальную рабочую версию студии». Физический результат BUILD/WORKING — PASS по свидетельству владельца; первая попытка остаётся зарегистрированной как FAIL. Отдельный журнал второго прохода, SHA итогового Studio EXE, замеры warm Instant Build и отдельная проверка Vulkan/GGUF не предоставлены. Не считать это автоматическим разрешением Stable Promotion.
- **P0 [#96](https://github.com/dreamkinRU/drmBuildManager/issues/96) — подготовка защищённого продвижения PASS, публикация ожидает точного разрешения владельца:** [Draft #98](https://github.com/dreamkinRU/drmBuildManager/pull/98) HEAD `10f2dc3ff7908ecf23b6007840c7dbbce2d5f4d0`: version-neutral receipt/provenance/CAS validators, actual guarded REST writer, rollback draft probe, exact Windows Stable-to-Stable E2E and owner-gated recovery for failed runner. [Read-only audit 52772319100](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52772319100) PASS; fresh bundle 18249691868 / evidence 18248099956 (all SHA-256 verified); candidate equals published Preview, zero rebuild in audit. 54/54 local Python contracts PASS; [Windows Contract 52784579518](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52784579518) PASS, publish/recover/preflight SKIPPED; legacy contract 52784579369 PASS, publication SKIPPED. Auto-triggered Fast 52784579324 CANCELLED (compile step CANCELLED), Studio Production SKIPPED; no new candidate built/published. Approval request idle, Stable v0.1.29 unchanged. Do not reuse historical request or claim actual publication until network E2E and gate PASS.
- **P0 [#100](https://github.com/dreamkinRU/drmBuildManager/pull/100) — code + Windows CI PASS**, Draft candidate v0.1.39 HEAD `88088bd8d22f452eda2b769a3fc43cb494c2aa44`: cache → candidate → exact Tauri binaries → bounded HTTPS retry incl. TLS/temporary DNS/incomplete response; SHA-256/size pins; cp1252-safe errors. 16/16 runtime tests, candidate metadata 3/3. [Fast 52769459900](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52769459900) PASS; [Native 52769459907](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52769459907) PASS; Studio Production 52769459927 SKIPPED. [Staged artifact 18250242055](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52769459907/artifacts/18250242055), EXE SHA-256 `2142b46b8f9b0281fb280cb77885b24e53da1b170b98b9961d77208a15725c62`; four files verified. Not merged/published/physically accepted. Preserve current main CAS for v0.1.38 promotion before integrating v0.1.39.
- **P1 [#51](https://github.com/dreamkinRU/drmBuildManager/issues/51) — OPEN, не блокер Stable:** владелец подтвердил блокировку «Собрать и запустить» при работающей Studio — штатное поведение, PASS, не дефект. Windows native warm preparation v0.1.38 845/850 мс; v0.1.39 607/574 мс, 14 CACHED + 1 SKIPPED, click-to-window 2008/1930 мс. Это runner, не физические замеры владельца. Для последующей оптимизации ≤1000 мс — два последовательных запуска после штатного завершения первого процесса Studio, тот же PID Builder, без сброса кэшей; не требовать одновременно две сборки.
- **P1 [#45](https://github.com/dreamkinRU/drmBuildManager/issues/45) — PARTIAL:** one owner-authorized isolated Windows Runtime+Shader [run 52769975703](https://github.com/dreamkinRU/drmLLMstudio/actions/runs/52769975703), [Draft #548](https://github.com/dreamkinRU/drmLLMstudio/pull/548), tested HEAD `6e010e585dab91037005f244e2f29d8a33d37733`: offline native compile PASS (~10m10s), pack verification FAIL: documented Windows API-set `api-ms-win-core-synch-l1-2-0.dll` treated as unresolved PE dependency. No accepted candidate, physical Vulkan/GGUF NOT_RUN. Evidence 18248858306 (SHA-256 `7728085884984e9d5128eceee957f29b9ed78d47306c09505c26a62d5ad6257e`). Narrow exact API-set fix plus quarantined compile-only checkpoint prepared at HEAD `61db8e11a59c21769c1181720bcdc42ff44e2f2c`, runtime contract 34/34 local PASS; no new run. One authorized compile consumed; any new isolated compile requires fresh owner authorization. Studio main/Shader Freeze unchanged.
- Release Gate, portable-only, cache preservation, CAS force=false, no independent workers, no self-acceptance, rollback only on publication error. Both product main branches and channels unchanged during this work.

---


## Кандидат v0.1.30 — в подготовке (28.12.2026)

- [PR #78](https://github.com/dreamkinRU/drmBuildManager/pull/78) интегрирован в `main` (`b300da6c`): Environment Doctor различает MISSING, ERROR, TIMEOUT и OK; Fast PR [52314810535](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52314810535) PASS. PR #69 закрыт без merge как дубль.
- Версия кандидата повышена согласованно в Cargo.toml, Cargo.lock и tauri.conf.json. Stable и Preview остаются v0.1.29. Новый EXE требует собственного Fast и точного SHA-256; физическая приёмка и публикация не выполнены. Не переименовывать старый EXE в новую версию.
- #51 — оптимизация Instant Build остаётся открытой (физический warm v0.1.29: 1246 мс; цель ≤1000 мс не достигнута). #45 — независимая исходная компиляция Runtime/Shader остаётся PARTIAL, не блокирует самостоятельный выпуск Builder. Studio не изменяется.

## Актуальное состояние — 28.12.2026 (Stable и Preview v0.1.29)

**Stable Promotion — PASS, релизный этап CLOSED.** [Run 52308130269](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52308130269) завершён успешно; [итоговый отчёт issue #73](https://github.com/dreamkinRU/drmBuildManager/issues/73#issuecomment-8152469637) опубликован, issue закрыт как COMPLETED.

- [Stable/latest](https://github.com/dreamkinRU/drmBuildManager/releases/tag/latest) и [Preview](https://github.com/dreamkinRU/drmBuildManager/releases/tag/preview) — v0.1.29. SHA-256 всех четырёх файлов совпадают между каналами. EXE `08b9e803945b7e20455e51cec56d73e381e51597c2b6cdd75682b98103472a7c`, `update.json` — `37e26dfb1cd66443be8294fe0b86b1151eb89118908cf34907d315eae4313528`.
- Реальное кнопочное обновление Stable `0.1.27 → 0.1.29` на Windows runner — PASS: точный диалог и явное подтверждение, перезапуск, health ack, сохранение настроек, проектов, журналов и неизменных профилей, `noFurtherUpdate=true`. [Evidence 18055152462](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52308130269/artifacts/18055152462) — PASS, SHA-256 архива `7d05cd169d1ff56b20b08aabf01868402af17a97e3a29d523418f6e770ba2569`.
- Zero Rebuild: `builderCompilations=0`, `studioCompilations=0`. Preview v0.1.29 и `main` `dbcf8f464552edbda4ff4a0e0d365970f96145e0` при финальной публикации не изменены.
- Исправления delivery интегрированы в [PR #74](https://github.com/dreamkinRU/drmBuildManager/pull/74), [PR #75](https://github.com/dreamkinRU/drmBuildManager/pull/75) и [PR #76](https://github.com/dreamkinRU/drmBuildManager/pull/76). Активация — `fdc3edae3b9b2d8990636a420785069c575fe446`, деактивация запроса — `5044bd527bb5531ddeb88d2f3bb38db60be6d2d4` с `[skip ci]`; активный request IDLE, повторных запусков нет.
- Физическая приёмка владельца относится к Preview; отдельная физическая проверка Stable на ПК владельца не заявлена. Успешный Windows CI не подменяет такую приёмку.

Ниже сохранены предыдущие снимки и продуктовая очередь; они не отменяют текущий статус выше.

---

## Local First — кандидат v0.1.29 (28.12.2026)

- Дефект Smart Revision: две обязательные проверки удалённого Git перед сборкой уже совместимого SHA. Ограничение ожидания в #71 не устраняет зависимость от сети.
- Обычная сборка закреплённого локального SHA больше не проверяет origin/main по сети. Синхронизация и переход на другую ревизию остаются явными операциями. Движок проверяет полный выбранный SHA, SHA профиля, идентичность репозитория и чистоту исходников; после сборки дополнительно сверяет origin. Кэши, контроль SHA-256 и происхождение EXE сохранены.
- Добавлена запись Local First и время локальной подготовки; отсутствие сетевой проверки не означает, что удалённая ветка актуальна. Холодное получение отсутствующих зависимостей остаётся отдельной операцией.
- Локальные UI-регрессии: Source Guard 11/11 и One Click Update 10/10 PASS. Нативная регрессия с запрещённым HTTPS Git: требуется подтверждение Windows CI (фиксированный SHA, минимальный реальный компилятор, отказ при устаревшем SHA/грязном Studio).
- База #71: [Fast 52159050674](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52159050674) PASS, [Production 52159687266](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52159687266) PASS, HEAD `9bdbb144275258d7b70196ee76c4aba03cdf7fdc`. Результат Production относится только к этому HEAD; новая сборка Builder требует собственного происхождения. Версия 0.1.29 ещё не опубликована.
- Stable v0.1.27 и опубликованный Preview v0.1.28 не менять. Один Fast для исправления, без повторного полного Production автоматически. Release Gate и физическая приёмка нового EXE ожидаются.

---

## Актуальный кандидат — v0.1.29 (27.12.2026)

- Физический отзыв владельца о Preview v0.1.28: перед началом сборки UI долго остаётся в состоянии «Ожидание / 0 шагов», затем сборка начинается. Причина конкретной паузы на ПК ещё не измерена. В коде обнаружены две сетевые проверки Git без прежних тайм-аутов.
- [Draft PR #71](https://github.com/dreamkinRU/drmBuildManager/pull/71): первая проверка заменена на `git ls-remote` без скачивания объектов, окончательный fetch и SHA-контроль сохранены. Сетевой Git ограничен 90 с, локальные read-only проверки — 60 с на команду, журнал и heartbeat 12 с, Stop для нативного fetch. Кэши не очищаются.
- [Fast #52157773171](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52157773171) PASS на точном HEAD `f9aeaa75c47f0acf9c1bda956a2b8e9fc92a0208`: 80/80 нативных тестов, 10/10 UI Source Guard, три реальных GUI-сценария PASS, отказ при ошибке компилятора/отсутствии EXE и восстановление updater PASS. Холодная подготовка Rust пропущена по существующему scope.
- [EXE](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52157773171/artifacts/17994249205), SHA-256 `03a737a3cb9cf4cf8c5c6172db2d2512b0d554d4040144704d74c9de9baee626` — проверен независимо от манифеста, совпадает с EXE из [GUI evidence](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52157773171/artifacts/17996055076). Это бинарник с версией 0.1.28 из #71, не опубликованный Preview.
- Измерения на Windows CI fixture: локальная Git-проверка 386/408/448 мс, engine profile 2090/2091/2394 мс при сборке тестовых репозиториев; warm native fixture 481 мс. Это не физический замер Studio, не доказательство цели Instant Build ≤1000 мс, не замер сети GitHub в пользовательском сценарии.
- Preview v0.1.28 опубликован по разрешению владельца: [Production 52153360950](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52153360950) и [Release-only 52153420710](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52153420710) PASS. Stable v0.1.27 неизменен. Физический запуск сборки 0.1.28 подтверждён владельцем, но завершение сборки и Instant Build не приняты. Текущие публичные SHA-256 4/4 каждого канала проверены, новые публикации не выполнялись.
- Подготовка v0.1.29: синхронизированы Cargo.toml, Cargo.lock и tauri.conf.json. Требуется Fast для нового точного HEAD (использовать проверенное повторное использование доказательств, если CI допускает). Далее Production с фактическим Studio и Release Gate; публикация только после отдельного согласия владельца. Main и каналы не изменять.

---

## Актуальный кандидат — v0.1.28 (27.12.2026)

- **Физическая сборка v0.1.27 — FAIL.** На ПК владельца npm ci с отсутствующим frontend receipt длительно не выдавал сообщений (не менее 421 с), затем продолжил сборку; дедлок не подтверждён. Toolchain verification 666 мс, graph initialization 58 мс. Worker упал на шаге 5/12: вложенный Vulkan shader CMake, каталог объекта 276 символов при лимите 250, MSVC C1083, Cargo exit 101.
- [Draft PR #70](https://github.com/dreamkinRU/drmBuildManager/pull/70): расчёт полного вложенного пути вместо порога длины worktree, короткий диск; миграция несовместимого CMake build с сохранением backup для обоих layout Cargo. npm: подробный вывод, предупреждение после 300 с тишины, общий предел 1800 с. Не считать тишину ошибкой установки. Кэши, SHA-проверки, Studio и Stable не изменяются.
- [Fast #52150408877](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52150408877) — PASS на исходном HEAD `99184e1ec1ff5c09c27750753a1584ba55cb29e4`, 77/77 нативных тестов, включая новые регрессии. Production [52150408857](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52150408857) SKIPPED. Реальная сборка Studio Windows 10 после исправления ещё не выполнена.
- Кандидат v0.1.28: три источника версии (Cargo.toml, Cargo.lock, tauri.conf.json) синхронизированы; требуется Fast на новом HEAD. Stable/Preview остаются v0.1.27; публикация Preview только после явного согласия владельца. Main до интеграции неизменен.
- P1 [#51](https://github.com/dreamkinRU/drmBuildManager/issues/51): Instant Build Meter v1.0 для текущего выпущенного v0.1.27 подготовлен, 22/22 синтетических тестов. Для v0.1.28 необходимо закрепить новый EXE SHA в измерителе после проверки артефакта/публикации. Тёплая пара и ≤1000 мс не подтверждены.
- P2: #65–#68 интегрированы в main; [Draft PR #69](https://github.com/dreamkinRU/drmBuildManager/pull/69) Fast [52147681271](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52147681271) PASS, отдельный кандидат, не включён в #70. Не подменять физическую приёмку CI.

---

## P0 / P1 / P2 — прогресс разработки (27.12.2026)

- **P0 Fast CI:** [PR #62](https://github.com/dreamkinRU/drmBuildManager/pull/62) merged, Fast [52138040334](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52138040334) PASS. После merge P2 выявлена повторная холодная подготовка Rust на любом push в main; [Draft PR #66](https://github.com/dreamkinRU/drmBuildManager/pull/66) ограничивает эту проверку изменениями её входов, оставляя полную регрессию. Пока не merged.
- **P1 Stable Promotion:** [PR #63](https://github.com/dreamkinRU/drmBuildManager/pull/63) merged в `release/stable-promotion`, Windows PowerShell Contract и Fast PASS; новые публикации блокируются пустыми доказательствами, `publish=false`. Stable/Preview остаются v0.1.27.
- **P1 Instant Build:** [PR #57](https://github.com/dreamkinRU/drmBuildManager/pull/57) merged. Анализатор независим от версии, 16/16 Python-тестов PASS на компьютере владельца. Исторический замер 1261 мс **не** является измерением текущего v0.1.27. Цель ≤1000 мс и оптимизация текущего реального критического пути **OPEN**: необходимы два сопоставимых warm-журнала и receipt для установленного EXE.
- **P2 Unified Workspace:** [PR #64](https://github.com/dreamkinRU/drmBuildManager/pull/64) merged: вручную запускаемый Environment Doctor без изменения кэшей, статистика событий сборки и ограниченная read-only история из манифестов, просмотр Stable/Preview без возможности публикации. [Draft PR #65](https://github.com/dreamkinRU/drmBuildManager/pull/65) добавляет самый продолжительный измеренный шаг из receipt. Документирование этапа не означает, что измерена задержка запуска Studio.
- **P2 осталось:** адресное восстановление Toolchain с явным согласием, причины инвалидации и прогноз по измерениям, безопасные owner-gated действия Release Control Center и приёмка настоящего продукта Windows 10. Успешные тесты не повторять ради тестирования; сохранять кэши, main менять только по проверенному PR, новую публикацию Stable не выполнять без отдельной приёмки.

---

## Актуальное состояние — 27.12.2026 (Stable v0.1.27)

**Stable Promotion — PASS, релизный этап CLOSED.** Владелец разрешил продвижение принятого Preview; физическое обновление до Preview v0.1.27 подтверждено ранее.

- [Stable/latest](https://github.com/dreamkinRU/drmBuildManager/releases/tag/latest) и [Preview](https://github.com/dreamkinRU/drmBuildManager/releases/tag/preview) — v0.1.27. SHA-256 4/4 совпадают, Preview неизменен. EXE `107742bddaeec57ea0a44e30c915d3ffa2404c77207d8a44a4d9f82b19a50cc2`.
- [Stable Promotion 52134474083](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52134474083) — PASS: preflight, проверка резервной копии, изолированная регрессия rollback, публикация. [Исправление сравнения конечных Git trees](https://github.com/dreamkinRU/drmBuildManager/commit/529166431ab22a020eb9ffc3d35970bfe3e4e971).
- [Резервная копия Stable v0.1.25](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52134474083/artifacts/17985398995) проверена; [доказательства Stable Promotion](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52134474083/artifacts/17986635355) сохранены. Zero Rebuild — PASS.
- Реальное сетевое обновление кнопкой Stable 0.1.25 → 0.1.27 в Windows CI — PASS: заменён только EXE, перезапуск и health ack, настройки, проекты, журналы и неизменные профили сохранены; дальнейшего обновления нет.
- Физическая приёмка владельцем относится к Preview; отдельная физическая проверка канала Stable не заявлена. Реальный сетевой rollback не выполнялся. Универсализация теста обнаружения будущих Preview остаётся открытой задачей.

## Предыдущий снимок — 27.12.2026 (Preview v0.1.27)

**Physical One Click Update — PASS.** Владелец подтвердил: «обновился кнопкой до 1.27». Подтверждение относится к обновлению, не к отдельным замерам производительности, памяти или сборке Studio.

- [Preview v0.1.27](https://github.com/dreamkinRU/drmBuildManager/releases/tag/preview) опубликован; Stable v0.1.25 неизменен, SHA-256 4/4 файлов Stable сохранены.
- [PR60](https://github.com/dreamkinRU/drmBuildManager/pull/60) и [PR61](https://github.com/dreamkinRU/drmBuildManager/pull/61) MERGED; продуктовый main `6bd40689e8d5e020ae06627c4b0cf9848436b70d`.
- [Fast Integration](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52128448539), [Fast Release Gate](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52132939586), [Release-only](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52133262413) — PASS. Zero Rebuild, сетевое обновление через WebView2 и перезапуск — PASS.
- [Принятый EXE](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52128448539/artifacts/17984056091), SHA-256 `107742bddaeec57ea0a44e30c915d3ffa2404c77207d8a44a4d9f82b19a50cc2`; [доказательства доставки](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52133262413/artifacts/17985207388).
- Приёмка кнопочного обновления CLOSED. Успешные тесты не повторять. Stable Promotion только по отдельному разрешению владельца. Универсализация теста обнаружения Preview остаётся открытой задачей.

## Предыдущий снимок — 27.12.2026 (v0.1.25)

**Stable и Preview v0.1.25 опубликованы; релизный этап CLOSED, физическая приёмка владельцем на Windows 10 — PASS 5/5.**

- [PR #55](https://github.com/dreamkinRU/drmBuildManager/pull/55) MERGED: исправлены три источника версии Builder. Исходный HEAD принятого EXE `6da26868bb3b3d4d59d3e0d4540058090accab53`; продуктовый main `e23daf200bd0be07669b7f23689d58daf5e27e3f`. [Коммит разрешённой публикации](https://github.com/dreamkinRU/drmBuildManager/commit/8b0b4e0c924e888bd47e3a861bc1bc95faee2ea5) в `release/stable-promotion`.
- [Stable/latest](https://github.com/dreamkinRU/drmBuildManager/releases/tag/latest) и [Preview](https://github.com/dreamkinRU/drmBuildManager/releases/tag/preview) — v0.1.25. SHA-256 всех четырёх опубликованных файлов совпали между каналами; EXE `fb52c35306175814333ac0081245fcc31a6d2a9c0be85d6a5499b3cf0d5b66bd`. Бинарник PR закреплён по хешу; отличающийся EXE повторной сборки main не подставлялся.
- [Fast PR 52106702361](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52106702361) PASS; [Fast main 52108157365](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52108157365) PASS; [Preview E2E 52109170277](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52109170277) PASS; [Stable Preflight 52109543751](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52109543751) PASS; [Stable Promotion 52110741203](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52110741203) PASS.
- Реальное кнопочное обновление Stable v0.1.24 → v0.1.25 на Windows runner: новый GUI, перезапуск, подтверждение работоспособности (health ack), сохранение настроек, проектов, журналов и неизменённых профилей, отсутствие повторного обновления — PASS. [Артефакт доказательств](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52110741203/artifacts/17976482297), [резервная копия Stable v0.1.24](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52110741203/artifacts/17977035414). Zero Rebuild при продвижении; локальная проверка rollback прошла. В успешной транзакции v0.1.25 аварийное восстановление не потребовалось.
- [Физическая приёмка владельца PR #55](https://github.com/dreamkinRU/drmBuildManager/pull/55#issuecomment-8120922895): Windows 10, 5/5 PASS — штатное обновление, версия v0.1.25 после перезапуска, сохранение настроек/проектов/кэшей, сборка и запуск Studio, отсутствие наблюдаемых зависаний и заметной утечки памяти. Это свидетельство владельца, не новый инструментальный замер агента; отдельный тест Vulkan/GGUF на этом релизе не заявлен.
- Исторический сбой [Stable Promotion 52106042726](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52106042726): манифест v0.1.25 указывал на EXE со встроенной v0.1.24. Автоматический rollback Stable и [восстановление Preview 52106559363](https://github.com/dreamkinRU/drmBuildManager/actions/runs/52106559363) завершились успешно. PR #55 создал настоящий v0.1.25. Старый EXE `67d3b848...` не является текущим релизным кандидатом; старые запросы публикации не повторять.

### Текущая очередь Product First

| Направление | Статус и следующий проверяемый результат |
|---|---|
| Релиз Builder v0.1.25 | **CLOSED / ACCEPTED.** Сохранить выпущенный Stable. Повторные релизные и физические тесты не требуются без изменения соответствующего кода. |
| Modular Build Graph A/B | **A CLOSED; B PARTIAL / OPEN** — [#45](https://github.com/dreamkinRU/drmBuildManager/issues/45). [PR #46](https://github.com/dreamkinRU/drmBuildManager/pull/46) MERGED: локальные Frontend/Desktop, замороженные Runtime/Shader, Legacy и импорт 745 сохранены; [Fast](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51957984529) и [Native](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51957984572) PASS, [Production](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51957984497) SKIPPED. Полная независимая исходная компиляция Runtime/Shader не доказана. Studio #354/#355 приостановлены; это не блокер релиза Builder. |
| Instant Build | **NEXT** — [#51](https://github.com/dreamkinRU/drmBuildManager/issues/51) OPEN, [#49](https://github.com/dreamkinRU/drmBuildManager/issues/49) CLOSED, [PR #52](https://github.com/dreamkinRU/drmBuildManager/pull/52) MERGED. Цель: ~1000 мс полного warm-профиля при сохранении проверок SHA-256, инвалидации, холодной подготовки и Production. |
| Environment Doctor | WAIT — предварительная диагностика и адресное восстановление инструментов без уничтожения исправных кэшей. |
| Build Intelligence | WAIT — план до сборки, причины cache hit/miss, история и прогноз по фактическим измерениям. |
| Release Control Center | WAIT — интеграция существующих доказательств CI, артефактов и каналов в Unified Workspace с разрешением владельца на Stable. |

### Следующая продуктовая задача — Instant Build (#51)

Измеренный ориентир: [физическое сравнение владельца от 27.12.2026](https://github.com/dreamkinRU/drmBuildManager/issues/51#issuecomment-8119605812) — 1887 → 1261 мс полного warm-профиля, Toolchain verify 1071 → 456 мс, 12/12 проверенных cache-hit, запуск Studio PASS. 1261 мс измерено на оптимизированном EXE со встроенной **v0.1.24** (`67d3b848...`), до исправления версии PR #55. Не переносить это число на выпущенный EXE v0.1.25 как новое физическое измерение.

- При продолжении #51 получить сопоставимые последовательные измерения на текущем точном EXE, закреплённом Studio SHA и одинаковых настройках профиля; отделить engine profile от времени GUI click-to-launch. Не запускать повторные релизные тесты.
- Сокращать только доказанные задержки обязательных проверок Toolchain; полные SHA-256, tamper invalidation, кэши, fallback, cold provisioning, Production и Windows 10 сохранять. Цель 1000 мс ещё не достигнута.
- Работать в отдельном Draft PR по разрешению владельца. Независимых исполнителей не запускать, Stable не менять, CAS force=false, Studio не изменять.

---

## Исторический снимок — 26.12.2026 (v0.1.20)

**Stable и Preview v0.1.20 опубликованы, физическая приёмка обновления и работы Builder владельцем завершена.** [PR #44](https://github.com/dreamkinRU/drmBuildManager/pull/44) объединён squash: принятый исходный HEAD `53adcb0ef68663215a8c1078112f907de1a462ef`, кодовая база main `931c58680efd86b3f296a4649ec60f84681fe7b1`. Git tree `49f6b158419de290a0ab77e38feadf6476ddf77d` совпал с принятым HEAD. Последующие документальные коммиты не меняют код или опубликованный EXE.

- [Fast 51943848832](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51943848832) PASS (61/61 нативных тестов); [Production 51943848865](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51943848865) PASS (реальный импорт/запуск Studio Preview 745, пять нативных ворот); [Historical 51943848879](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51943848879) PASS (воспроизведён тихий rollback исходной 0.1.17 и проверен внешний мост); [Release-only 51945139781](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51945139781) PASS.
- [Приёмка владельца PR #44](https://github.com/dreamkinRU/drmBuildManager/pull/44#issuecomment-8092583352): обновление прошло, приложение работает, принято. Исправлены атомарная замена файлов, внешний recovery, изоляция режимов install/rollback и удаление переменных транзакции перед перезапуском. Исторический сценарий с наследованием rollback воспроизведён на оригинальном EXE; подтверждение владельца относится к успешному обновлению/работе, не к отдельному новому тесту Vulkan GGUF.
- [Stable Preflight 51946404129](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51946404129) PASS (publish skipped); [Stable Promotion 51946686157](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51946686157) PASS. [Stable/latest](https://github.com/dreamkinRU/drmBuildManager/releases/tag/latest) v0.1.20, [Preview](https://github.com/dreamkinRU/drmBuildManager/releases/tag/preview) v0.1.20. SHA-256 всех 4 публичных файлов совпали между каналами; EXE `e919a34b3e16a0d4246adece958ee4c6f5939467b441e139f3b369f4dd9c8cf5`. Реальная кнопка Stable 0.1.18 → 0.1.20, перезапуск, сохранность данных, отсутствие повторного обновления PASS. Компиляций Builder и Studio при продвижении — 0.
- Доказательства: [принятый артефакт 17911016561](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51943848865/artifacts/17911016561), [Stable delivery 17910898436](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51946686157/artifacts/17910898436), [резервная копия 0.1.18 17911672427](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51946686157/artifacts/17911672427). Локальный rollback fixture PASS; фактический сетевой аварийный rollback не был необходим и не доказан.
- Текущая физическая Vulkan/GGUF приёмка модульного Studio 745 не подтверждена отдельно. Исторические подтверждения не переносить автоматически. Не считать импорт/запуск готового модульного пакета доказательством независимой локальной компиляции его частей.

Исторические снимки ниже не являются текущими статусами.

## Исторический снимок проверки релизного кандидата Builder v0.1.21 — 26.12.2026

- [Draft PR #46](https://github.com/dreamkinRU/drmBuildManager/pull/46) реализует локальную сборку Frontend/Desktop с замороженными Runtime/Shader. Полный source-built граф Runtime/Shader остаётся PARTIAL в [#45](https://github.com/dreamkinRU/drmBuildManager/issues/45), не является обязательным условием самостоятельного релиза Builder.
- После успешных Fast и Native отдельный этап **стадирует, но не публикует** Portable ZIP и direct-update payload, привязанные к PR HEAD. Проверяет Fast SHA-256, файлы и лимиты манифеста, версию выше опубликованного Stable. Использует ранее принятое Native-доказательство при неизменных продуктовых входах; сборка Studio не запускается.
- Контрольное ускорение CI-only изменений: [Fast #51956174018](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51956174018) PASS за 44 секунды; [Native #51956174158](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51956174158) PASS за 28 секунд с повторным использованием [Native #51953816934](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51953816934). Реальные продуктовые изменения по-прежнему требуют полного Native.
- Первый запуск нового этапа упаковки должен быть отдельно подтверждён CI. Для публикации необходимы последующая приёмка и разрешение владельца; main/Stable v0.1.20 не изменены, Studio #354/#355 приостановлены.

## Историческая программа развития — 26.12.2026 (замещена актуальной очередью выше)

Порядок направлений согласован владельцем 25.12.2026. Завершённые работы не повторять.

1. **Modular Build Graph — PARTIAL / ACTIVE.** Этап A (проверенный импорт 13 закреплённых активов Studio Preview 745, отдельный профиль, Legacy совместим, GUI launch, доставка Builder) — CLOSED. Этап B (активация локального компонентного графа и доказательство избирательной сборки) — NEXT, критерии ниже.
2. **Instant Build — WAIT.** Оптимизировать измеренный критический путь Toolchain; ориентир Smart Skip 1000 мс против исторических 3198 мс в сопоставимых условиях, без ослабления SHA-256. Не начинать новый бенчмарк до готовности маршрута этапа B.
3. **Environment Doctor — WAIT.** Предварительная диагностика, адресное восстановление, общий контекст Toolchain. Приёмка: моделируемые отказы обнаруживаются до компиляции, исправные кэши сохраняются.
4. **Build Intelligence — WAIT.** План до сборки, причины cache hit/miss, локальная история и прогноз по измерениям. Использовать существующие receipts, manifests и stepTimings.
5. **Release Control Center — WAIT.** Интегрировать существующие CI, артефакты, каналы и Stable Promotion в Unified Workspace. Приёмка: привязка к HEAD, Zero Rebuild, Stable только по разрешению владельца.

Windows 10, Portable-only, Cache First, CAS force=false, отдельные рабочие PR, без запуска независимых исполнителей. Целевой показатель 1000 мс — ориентир, не подтверждённый результат. Не расширять обязательный scope за пределы двух проектов.

## Исторический план задачи — Modular Build Graph B ([#45](https://github.com/dreamkinRU/drmBuildManager/issues/45))

**Цель:** настоящий локальный профиль Studio с независимо отслеживаемыми frontend/runtime/shader/desktop и избирательной сборкой, а не повторная проверка готового импорта.

- Фактический разрыв: `profiles/drmllmstudio-modular-745/profile.json` содержит единственный process-step `acquire_release` без `component`. `Graph::new` в `portable-next/src/build_graph.rs` при всех пустых component возвращает `None`; модульный граф не используется этим профилем. Существующий адаптер уже проверяет и переиспользует закреплённые файлы по SHA-256. Это успешный маршрут доставки, не локальная независимая компиляция.
- Сверить реальные поддерживаемые команды Studio для отдельных компонентов на выбранной закреплённой ревизии (live Studio main на 26.12.2026: `fe4852bc89dc00c4fbc6fb9a6e8c07b1c45f2b68`; PR317 merged). Не изменять Studio, Shader Freeze и принятый импорт 745; не выдавать вымышленные команды за поддерживаемые. Если контракт независимого Shader отсутствует, отметить конкретный внешний блокер и реализовать только доказанные компоненты.
- Добавить отдельный локальный модульный профиль/маршрут с реальными component-steps и receipts; оставить Legacy и импорт 745 без изменений. Подключить граф к GUI Builder. Перед запуском проверять полные хеши необходимых outputs, зависимости Runtime→Shader и frontend/runtime/shader→Desktop, бюджет Runtime. Сохранять кэши.
- **Приёмка:** фактический профиль даёт `Graph::new = Some`, команды строят/формируют реальные выходы с корректными SHA-256; изменение известного frontend-only входа не пересобирает Runtime/Shader; изменение Shader не инвалидирует независимые Frontend/Runtime при неизменных входах и контракте; Runtime-инвалидация затрагивает зависимые Shader/Desktop; tamper вызывает отказ/безопасное восстановление; повторный запуск подтверждает cache-hit (без лишней компиляции); реальный GUI запускает проверенный Desktop. Legacy и импорт 745 не ломаются. При отсутствии поддержки раздельного билда — статус PARTIAL, не подменять импортом прежнего комплекта.
- Один целевой цикл Fast/Production на рабочем PR после реализации; не перезапускать историческую регрессию updater или уже принятую доставку 745 без изменения соответствующего кода. Stable v0.1.20 не изменять.

## 25.12.2026 — исторический снимок Stable/Preview v0.1.18

Stable и Preview v0.1.18 были опубликованы; физическая приёмка владельцем подтверждена в [PR #43](https://github.com/dreamkinRU/drmBuildManager/pull/43#issuecomment-8066819748). Принятый HEAD `d635ced4`, squash merge `7b2011c6`. [Fast](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51780327817), [Production](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51780327875), [Release-only](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51782877258), [Stable Promotion](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51789469016) — PASS. SHA-256 4/4 совпали; реальное сетевое обновление 0.1.17 → 0.1.18 и доставка без пересборки подтверждены.

## 25.12.2026 — Smart Skip, кандидат v0.1.18

HEAD измерений `83bb2097`: [Fast 51768626013](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51768626013) PASS; [Production 51768625992](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51768625992) PASS. Пять ворот PASS; Smart Skip 3/3, профиль 3198 мс, повторный Production 23447 мс, первый 84978 мс. Подготовка/проверка Toolchain 2240/686 мс, граф 57 мс, проверки Frontend/Worker/Desktop 2/122/83 мс. SHA-256 и запуск Studio подтверждены. Это измерение CI, не физическая приёмка владельца. Preview v0.1.18 готовится; Stable v0.1.17 не изменять. Новый EXE требует CI для новой версии; доставку выполнять из принятого артефакта без повторной компиляции.

## 25.12.2026 — физическая приёмка Preview v0.1.17

- Владелец принял Builder на физической Windows 10: «всё работает. память не течет». Статус: **ACCEPTED**, по свидетельству владельца; утечка памяти при эксплуатации не наблюдается.
- [PR #42](https://github.com/dreamkinRU/drmBuildManager/pull/42), исходный HEAD `8e6ff48d`, squash merge `36ac1670`.
- CI: [Fast](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51664185293) PASS, [Production](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51664185246) PASS, [Release-only](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51667474005) PASS.
- Сетевое обновление и SHA-256 подтверждены CI; повторных компиляций при доставке — 0.
- Preview v0.1.17 принят. Stable v0.1.7 не изменять. Первопричина прежнего скачка Commit не установлена; свидетельство владельца не означает доказательство отсутствия всех возможных утечек. Повторные тесты для этой приёмки не требуются.

## Цель и граница продукта

Одна локальная Desktop-программа для Windows 10 x64: выбрать drmBuildManager или
drmLLMstudio, проверенную ревизию, собрать только необходимые компоненты и
запустить подтверждённый EXE. Windows 11 — дополнительная регрессия, не замена
целевой Windows 10. Portable-only; NSIS, универсальный CLI и произвольные
проекты исключены из обязательного MVP. Legacy .NET/NSIS остаются историей.

## Снимок состояния (23.12.2026, исторический)

- По явному решению владельца PR #26 влит в `main`: merge-коммит `6566362`,
  head `af45ecb` (линия Preview v0.1.3→v0.1.7). Post-merge Fast на `main`:
  [run 51127165011](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51127165011).
  Head-ветка `test/webview-failures-5453d51e` сохранена на origin.
- GUI-негативные отказы (бывший блокер #6) закрыты на уровне CI:
  `tests/native/gui-failure-tests.ps1` (реальный WebView2, manifest `FAIL`,
  без ложного `SUCCESS`). Статус физических gates — ниже и в
  [docs/RELEASE_BLOCKERS.md](docs/RELEASE_BLOCKERS.md).
- PR #11–#13 закрыты как архивные **без merge** по решению владельца; ветки
  `experiment/visual-approval-ab-20261215`, `experiment/visual-ui-ab-20261215`,
  `experiment/visual-approval-ab-20261216-ui` сохранены на origin. Legacy .NET CLI
  по-прежнему история, в `main` не возвращался.
- Владелец подтвердил (22.12.2026): на физической Windows 10 через билдер v0.1.7
  **собрана и запущена Studio** (pin `690bdbb2`). Gate «Реальная Windows 10:
  компиляция + запуск» закрыт свидетельством владельца. Vulkan/GGUF CLOSED по свидетельству владельца ниже. 23.12.2026: PR #33 закрыл gate
  power-loss/multi-instance update (journaled recovery + update lock). Warm cache
  receipts восстановлены из архивных CI artifacts (run 51313710317). **Все gates закрыты.**
- Issue #5 закрыт как **descope** по решению владельца: отдельный CLI
  `plan`/`history` не требуется.
- Stable `latest` — **v0.1.7** (опубликован владельцем вручную 22.12.2026:
  сессионные креденшалы не имеют права на release-ассеты). Read-back проверка
  пройдена: SHA-256 всех ассетов совпали с `update.json`, self-профиль указывает
  на `refs/remotes/origin/main`, Studio pin `690bdbb2`. Gate stable self-profile
  закрыт. Preview `preview` — v0.1.7 (те же биты, SHA `af45ecb`). Предыдущий
  stable v0.1.2 (sourceSha `409e98f7`) сохранён владельцем локально.
- **23.12.2026 — кандидат v0.1.11**: main `993f8ec` (PR #33, journaled power-loss
  recovery и multi-instance update lock). PR #30 (`666ef99`) сериализовал
  updater-хелперов и verified backups; PR #32 синхронизировал версии в
  README/ROADMAP. Последующие коммиты готовят native Cargo target к
  аудированному absolute drive path и миграцию несовместимых CMake-деревьев
  перед Cargo build. Fast CI green на main: run 51410746880. Preview v0.1.11
  публикуется после CI green на PR и решения владельца.

## Решение владельца 22.12.2026 — финальная приёмка

- Vulkan/GGUF: CLOSED (owner evidence): Studio v0.1.12, RX 7800 XT, backend VULKAN, Qwen2.5 Coder 14B Instruct, 25.58 t/s, VRAM 10.50/15.98 GiB, завершённый ответ. Скриншот предоставлен в чате; точный SHA запущенной Studio не установлен. Повторную физическую приёмку не требовать.
- Signing: DESCOPE для личного использования, UNSIGNED. SHA-256 не заменяет независимую подпись; предупреждения SmartScreen возможны. Публичное распространение требует отдельного решения.
- Warm cache: **CLOSED 23.12.2026 (архивные доказательства, run 51313710317)**:
  `studio-cache.json` target_hit=true, gui_seconds=46.02, cargo_downloaded=0;
  `repeat-benchmark.json` first=46.02s → repeat=32.18s (warm ~30% ускорение).
  Холодный профиль на main (run 51399780072): 1075.06 с. Все gates закрыты.
- Update recovery: обычное обновление и rollback не повторять; **23.12.2026 —
  CLOSED (PR #33)**: write-ahead journal (staging/started/backup/apply/committed/
  rolled-back), atomic apply через verified .new + rename, boot-time recovery,
  exclusive .app-update.lock. Тесты: journal contract, interrupt/rollback/committed/
  corrupt/lock-contention сценарии, boot-guard end-to-end recovery
  (`tests/native/update-recovery-tests.ps1` в Fast CI).
- Stable v0.1.7 сохраняется; кандидат v0.1.11 готовится к публикации в preview.

## Снимок состояния (21.12.2026, исторический)

- Main baseline `0b6df2de314ad66a260708edb99073e7dc3b89bd`; Draft PR #26,
  тестовый HEAD `6f8db78b30db2667a33f814995dddbff1e491a3f`.
  Опубликованная v0.1.4 Preview собрана из product commit
  `3acf7ecad0e62ec7bb2e31bf0b01337871ab6aeb`. Последующие коммиты —
  только CI workflow и тестовый стенд; они не заменяли опубликованный EXE.
- Stable `latest` остаётся v0.1.2: его фактический опубликованный self-профиль
  содержит прежнюю candidate-ветку. PR #23 исправил self-профиль в main, но
  не доставил его в rolling release. Не считать это закрытым пользовательским gate.
- v0.1.4 Preview (раньше кандидат v0.1.3): self target — `refs/remotes/origin/main`, Studio target
  — `690bdbb2c48558bf943064526e6171320ddb1fcd` (main Studio на момент сверки).
  Команды сверены с Portable workflow Studio; этот pin становится кандидатом,
  подтверждённым Windows CI-кандидатом, но не физической Windows 10 приёмкой.
- Старый Studio pin `35eaf44441634af0877b64b81b8250d063b704e5` и его
  exact-target cache не удаляются. Новый профиль закономерно создаёт новый ключ.
- Последний проверенный HEAD 6f8db78b: Fast #50813471584 PASS, Production
  #50813471613 PASS, Studio G1–G5. Опубликованный продукт 3acf7eca: Fast
  #50807600207 PASS (40/40 Rust tests), Production #50807600187 PASS
  (G1–G5, реальная Studio сборка через GUI, CPU GGUF smoke).
- Сетевой сценарий #50813478491 PASS: v0.1.3 → v0.1.4 через настоящую кнопку
  WebView2, выход прежнего PID, новый PID, SHA-256 всех файлов, health-ack,
  сохранение настроек, списка проектов и журналов, повторная проверка без
  скачивания, fallback с отстающего Stable на Preview. Независимый тест реального
  PowerShell-helper на опубликованных файлах тоже PASS.
- Production log: 13 шагов профиля за 1050688 мс (cold Studio compile). Repeat build benchmark в этом запуске SKIPPED, ускорение warm не доказано.
- Preview v0.1.4: владелец разрешил публикацию только prerelease preview после CI. Пользовательская v0.1.3 получила отказ при Stable v0.1.2; новый кандидат при отставании Stable проверяет Preview, предлагает явное согласие, сохраняет выбранный канал. Понижение запрещено в обоих каналах. Для первого перехода из старой v0.1.3: Настройки → Канал обновлений Preview → Сохранить настройки → Обновить приложение. Stable latest неизменен.
- Приёмка v0.1.4: Preview опубликован; сетевой сценарий принят CI. Физическая
  Windows 10 на машине владельца всё ещё OPEN, и самоприёмка MASTER запрещена.
  Выполнять [Windows 10 acceptance](docs/WINDOWS10_ACCEPTANCE.md).
- Физическая Windows 10, GPU Vulkan RX 7800 XT, фактическое обновление между Preview сборками, SmartScreen и recovery после отключения питания остаются OPEN.

### Build Recovery — v0.1.6 (кандидат)

- v0.1.5 опубликована из `7f7fa2957d419157ed69ad05122984db52f0e379`: Fast #50830935868 PASS, Production #50830935936 PASS, Preview update #50835186729 и read-back #50835456455 PASS.
- Физический запуск v0.1.5: 19:06:24–19:06:32, скачивание Rust завершено, SHA-256 проверен; системный tar не смог запустить внешний XZ. Компиляция не началась. Это подтверждённый OPEN блокер Toolchain Manager.
- Кандидат v0.1.6: gzip вместо XZ, явный системный tar, штатная ZIP-распаковка, сохранение существующих кэшей. Проверка холодного provisioning использует тот же PowerShell 5.1 скрипт, что встроен в EXE, без Rust/XZ на PATH; повторный запуск обязан использовать кэш. CI и физический повтор пока pending. Stable/latest и main неизменны.

### Build Recovery — v0.1.7 (кандидат)

- v0.1.6 опубликована из `99eca4d21a890e7d2adf4a58c997523166bb564b`; Fast #50843013340 (42/42, cold Rust and warm cache PASS), Production #50843013306 (G1–G5), publish/update/read-back #50845706447 PASS.
- Физический запуск 19:29:03–19:32:10: Rust gzip скачан и распакован, Node 22.23.5 подготовлен, CMake/Ninja, LLVM и Vulkan SDK из кэша. Preflight PASS за 186 с. Следующий блокер: standalone Cargo ошибочно получил `+1.100.1`; cl.exe отсутствовал в PATH. Компиляция не началась.
- v0.1.7: режим определяется проверкой Cargo, оба бинарника проверяются на точную версию, исполняются из того же PATH сборки по полным путям, проверенный +pin снимается только для standalone. MSVC: vswhere UTF-8, cmd /s /c, UTF-16LE SET, проверка x64 среды и явная диагностика отсутствующих компонентов. Новые нативные тесты фактического standalone Cargo и активации MSVC без Developer Shell. Кэши сохраняются; физический gate OPEN, CI pending.

### Build Recovery — v0.1.11 (кандидат, 23.12.2026)

- Main `993f8ec` (PR #33): journaled power-loss recovery и multi-instance update
  lock. Write-ahead journal общий для Rust app и PowerShell helper; atomic apply
  через verified .new + rename; boot-time recovery; exclusive .app-update.lock.
  Fast CI green на main: run 51410746880.
- PR #30 (`666ef99`): сериализация updater-хелперов и verified backups перед
  заменой EXE. Fast CI green: run 51348711774.
- PR #32: синхронизация версий v0.1.7 stable / v0.1.11 candidate в README и ROADMAP.
- Кандидат готовит: pin native Cargo target к аудированному absolute drive path
  (`f73b8f3`), миграцию несовместимых native CMake-деревьев перед Cargo build с
  сохранением старых outputs (`6cc0dc0`, `570f5a4`), regression evidence для
  cold native migration (`0080ba4`).
- CI: Fast green на main (51410746880). Production на PR ветке. Публикация в
  preview — после green CI и решения владельца.

## Инструкция физической приёмки

[Windows 10 — точные шаги и доказательства](docs/WINDOWS10_ACCEPTANCE.md).
После фактического теста владельца только он выставляет итоговый вердикт.

## Историческая очередь приёмки MVP (не текущая программа развития)

| Stage | Реализация / критерий | Gate |
|---|---|---|
| +1 Release Correction | Preview opt-in, фиксированный манифест, только изменённые файлы, startup handshake и rollback, отдельный кандидат; stable неизменен | новый CI + реальный update |
| +2 Reliable Engine | исходный SHA и профиль, сохранение старых результатов, хеши всех outputs, манифест до launch, блокировка устаревшего EXE и dirty build | Windows regressions |
| +3 Local Build Graph | Frontend → Worker → Desktop; Fast проверяет receipts, Production повторяет команды и тесты; NSIS исключён | cold/warm и инвалидация |
| +4 Toolchain Manager | pinned Rust/Node, compact LLVM/CMake/Ninja, проверка Vulkan и MSVC, фактические версии и диагностика | preflight + чистая Windows 10 |
| +5 Product Acceptance | self-build, актуальный Studio Portable + worker рядом с EXE, CPU GGUF на закреплённой тестовой модели, update между Preview, запуск, сохранность пользовательских данных | CI + владелец |

## Сборка

Fast — локальный режим по умолчанию. Graph cache хранит SHA дерева выбранных
входов, команды, параметры инструментов и SHA outputs. Desktop зависит от
обоих component receipts. Изменение известного frontend-only пути не
инвалидирует Worker; неизвестные пути учитываются консервативно. Production
всегда выполняет тесты и команды; нативные compile caches сохраняются.
Недоверенный прежний output переносится в backup, а не объявляется новым.
Успех компилятора, подтверждённый артефакт, запуск процесса и продуктовая
приёмка — разные факты.

## Релиз

Fast CI → Production CI на том же SHA → artifact
`builder-preview-update-<SHA>` → явное решение о публикации Preview
(`publish-preview-update` label или workflow dispatch `publish_update`).
Канал Preview отдельно от latest, без ZIP для обновления. Stable/latest не
изменяется этой веткой/workflow. Подписание исключено из личного MVP решением владельца; защита от компрометации канала и полноценное восстановление после потери питания не доказаны.
Физическая приёмка Windows 10 и запуск Studio на реальной RX 7800 XT —
отдельные обязательные доказательства, не заменяемые Windows runner.
Релиз/merge — только после явного решения владельца.

## Управление

MASTER интегрирует и проверяет; независимых исполнителей запускает только
владелец. Динамическая очередь вместо фиксированных трёх ролей. Новые задачи
должны устранять конкретный блокер. Статусы и SHA брать из live GitHub CI,
а не копировать устаревшие снимки.


## Stable v0.1.17 — 25.12.2026

- Владелец принял Preview на Windows 10: всё работает, утечка памяти не наблюдается. Явно разрешено продвижение в Stable/latest.
- Исходный SHA `8e6ff48d8d40e3709f11034d03ced2406b50c1c3`; EXE SHA-256 `dc9a7fca07dda5c81d7f0141e107f70e34e67dd7311a1ca1005f1ada08329989`.
- [Stable/latest](https://github.com/dreamkinRU/drmBuildManager/releases/latest) v0.1.17; четыре файла совпадают с Preview по SHA-256, Preview не изменён по проверенным хешам.
- CI: [Fast](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51664185293), [Production](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51664185246), [Release-only](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51667474005), [Capability Probe](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51677749717), [Preflight](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51678149215), [Stable Publish](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51678277936) — PASS.
- Stable E2E выполнен в успешном задании публикации без компиляции; [артефакт доказательств](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51678277936/artifacts/17805389449) существует, содержимое отдельно не прочитано. Rollback не потребовался, аварийная ветвь не испытана.
- Независимый маршрут push через `release/stable-promotion` доказан. Перед следующим релизом обязательны новый запрос владельца, актуальные SHA и baseline, новый preflight и backup, проверка rollback и устранение жёсткой привязки к артефакту v0.1.17. Не запускать повторно старый запрос. Интеграция универсального механизма завершена позднее (см. следующий раздел).


## Постоянная инфраструктура Stable Promotion

- Проверенный HEAD: `2b555b239977a24dd13408d741ed71e5347fcc17`.
- [Infrastructure CI 51682366340](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51682366340): Preflight PASS, Verify Backup и локальная Rollback Regression PASS, Publish SKIPPED.
- Шесть файлов интегрированы без экспериментального probe. Запрос publish=false; повторная публикация v0.1.17 запрещена. Динамический backup, CAS, идемпотентность, Zero Rebuild.
- Ограничение: реальный сетевой rollback не проверен; локальная регрессия не заменяет его. Для будущего релиза требуется явное разрешение владельца и актуальный запрос в release/stable-promotion.
