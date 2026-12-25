# drmBuildManager — Product First

## Актуальное состояние — 25.12.2026

Stable и Preview v0.1.18 опубликованы; физическая приёмка владельцем подтверждена в [PR #43](https://github.com/dreamkinRU/drmBuildManager/pull/43#issuecomment-8066819748). Принятый HEAD `d635ced4`, squash merge `7b2011c6`. [Fast](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51780327817), [Production](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51780327875), [Release-only](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51782877258), [Stable Promotion](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51789469016) — PASS. SHA-256 4/4 совпадают между каналами; реальное сетевое обновление кнопкой 0.1.17 → 0.1.18, перезапуск и сохранение пользовательских данных подтверждены. Доставка без пересборки. Реальный сетевой rollback инфраструктуры не проверен.

Исторические снимки ниже не являются текущими статусами.

## Утверждённая программа развития — 25.12.2026

Владелец согласовал пять направлений. База `b3831bfa`, Stable/Preview v0.1.18. Закрытые работы не повторять.

1. **Modular Build Graph — ACTIVE.** Сверить актуальные контракты Studio; независимые Runtime и Shader, безопасный порядок и параллелизм. Приёмка: изменение одного модуля не вызывает необоснованной пересборки других; прежние профили совместимы.
2. **Instant Build — WAIT.** Оптимизировать измеренный критический путь Toolchain; ориентир Smart Skip 1000 мс против исторических 3198 мс в сопоставимых условиях, без ослабления SHA-256.
3. **Environment Doctor — WAIT.** Предварительная диагностика, адресное восстановление, общий контекст Toolchain. Приёмка: моделируемые отказы обнаруживаются до компиляции, исправные кэши сохраняются.
4. **Build Intelligence — WAIT.** План до сборки, причины cache hit/miss, локальная история и прогноз по измерениям. Использовать существующие receipts, manifests и stepTimings.
5. **Release Control Center — WAIT.** Интегрировать существующие CI, артефакты, каналы и Stable Promotion в Unified Workspace. Приёмка: привязка к HEAD, Zero Rebuild, Stable только по разрешению владельца.

Порядок +1 → +2 → +3 → +4 → +5; совместимые изменения объединять. Windows 10, Portable-only, Cache First, CAS force=false, отдельные рабочие PR, без запуска независимых исполнителей. Целевой показатель 1000 мс — ориентир, не подтверждённый результат. Расширение за пределы двух существующих проектов не входит в текущую приёмку.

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

## Текущее состояние (23.12.2026)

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

## Очередь приёмки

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
