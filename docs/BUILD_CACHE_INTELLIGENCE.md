# Build & Cache Intelligence — дорожная карта
Источник решения владельца: [Issue #105](https://github.com/dreamkinRU/drmBuildManager/issues/105). База main `c44f54e852918aa2d525cb08bddd7b2274f6d90c`, 31.12.2026.

## Цель (локально + GitHub Actions)
Решение владельца 31.12.2026: прекратить гонку за 1–2 секундами Instant Build, последовательно устранить системные повторные работы. #51 не является блокером. #45 остаётся PARTIAL в части независимой компиляции Runtime/Shader; Studio не изменять.

## Исходные доказательства
- main c44f54e852918aa2d525cb08bddd7b2274f6d90c; Preview v0.1.41, Stable v0.1.38.
- PR #103: [Fast PASS](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53004068642), [Native PASS после retry](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53004068694), [Main PASS](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53006488208), [Production SKIPPED](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53004068657). Первые шесть Native jobs: 3356 runner-секунд, из них 2678 (79,8%) ожидание Fast. PR и Main на одном SHA f2251c818be6: компиляция 118 и 177 с. Причину второго cache miss отделить от факта.
- Локальные receipts/object tree привязаны к worktree, CMake использует абсолютные пути, Legacy GGML_CCACHE=OFF. Native CI привязывает загрузку пакетов к полному SHA/profile. Физические причины конкретной C++ пересборки ещё не измерены.

## Этапы, строго последовательно
- [ ] **1. CI Orchestration**: один координатор Fast producer, ноль ожидания Fast на Windows jobs, одна проверка общих контрактов, та же матрица/набор gate; строгий source SHA, tree, repo, PR, provenance, SHA-256. Main: импорт проверенного PR EXE только при точном SHA и совпадающих входах, не ослаблять Main regression/Release Gate; отсутствие/просрочка/ошибка — обычная сборка. Проверить на настоящем PR и (только после отдельного merge) Main. Измерить runner-minutes, critical path и повторные компиляции, не считать SKIPPED за PASS.
- [ ] **2. Unified Cache Architecture**: инвентаризация реальных каталогов, объёмов, TTL и ключей; разделить download cache, compiler cache, неизменяемые компоненты CAS, evidence. Content-addressed blobs SHA-256 + immutable manifest/recipe + ABI/toolchain; проверять каждый файл, safe paths/reparse, atomic publish, per-key locking, quarantine, rollback. Не объединять writable Cargo/CMake каталоги разных несовместимых входов; materialize по содержимому без изменения исходников. Проверить новый worktree/новый SHA/перезапуск/offline, повреждение, параллельность, неизменность старых кэшей. GC только отдельным согласованным решением, без удаления в ходе миграции.
- [ ] **3. Native Compilation Cache**: собрать baseline cold/warm/cross-SHA/cross-worktree из Cargo fingerprints, CMakeCache и ninja-log/-d explain; разделить configure, compile, link, downloads. Проверить поддержку sccache MSVC/C++ и режимов debug info, зависимости от абсолютных путей/flags/SDK; только после доказательства включать в Legacy. Shader Freeze, независимая исходная сборка Shader не заявляется. UI-only обязан давать 0 C++ объектов; настоящая C++ правка должна инвалидировать требуемые объекты, ABI-изменение — зависимых потребителей.
- [ ] **4. Dependency Intelligence**: компонентные ключи по проверенным входам и интерфейсам вместо широкого дерева/всего env/receipt; неизвестное влияние = fail closed. Матрица doc-only, UI-only, Desktop Rust, Runtime implementation/ABI, shader, SDK, lockfile, toolchain. Evidence key = точный EXE/компоненты + test suite + recipe + среда + source/provenance; не пропускать обязательные gates. Отдельно download cache без полного SHA и compiler cache с проверенными совместимыми inputs. Тесты cache poisoning/tamper/stale.
- [ ] **5. Efficiency Acceptance**: реальные Windows CI и физический Windows 10 владельца, cold→warm→UI change→native change→new worktree→offline→tamper recovery. Метрики: wall-time, runner-minutes, restore/save bytes/time, compile counts C++/Rust, cache hit/miss по компонентам, повторные downloads, peak commit/RAM, реальное окно/запуск и SHA. Сопоставимые входы, не обещать проценты без замера. Один итоговый CI на пакет; не повторять доказанное без изменений. Сохранить историю измерений и roadmap.

## Ограничения
Product First, отдельный Draft PR, CAS force=false, no independent workers, no merge/release без разрешения владельца; Stable/Preview и drmLLMstudio unchanged, Source Guard, Shader Freeze, Windows 10, SHA-256, Release Gate. Ни одна оптимизация не ослабляет приёмку. Все документы на русском.

## Детализация реализации этапа 1 (PR CI PASS, Main import ещё не принят)
1. Координатор producer в local-modular.yml работает на Ubuntu и один раз выбирает Fast для точного PR HEAD, дерева portable-next, репозитория и PR. Артефакт единственный, не просрочен, имеет точное происхождение. Ограниченный цикл ожидания сохранён в одном дешёвом задании; Windows Matrix и staging зависят от него через needs. Отказ producer блокирует зависимые jobs. Шесть профилей и все проверки реального окна/хешей, staging и тесты не удалены.
2. Общие платформонезависимые контрактные тесты из шести Native jobs выполняются один раз координатором. Fast сохраняет собственные проверки. Native evidence reuse остаётся в каждом профиле.
3. Main на cache miss ищет закрытый и слитый PR с head SHA = merge commit = текущий main SHA, одинаковым origin и branch Fast, полным обязательным набором gate и однозначным артефактом. GitHub может возвращать пустой pull_requests после merge; PR подтверждается через связь commit→PR. Скачивание в изолированную папку, SHA-256 и PE version перед копированием. Неуспех — прежняя компиляция. Main regression не выключается; Release Gate и protected publication не изменяются.
4. Ограничение: Main импортируется только при точном SHA; при squash/rebase/ином SHA — обычная сборка. Проверка фактического Main import невозможна до разрешённого merge. Координатор ещё расходует Linux runner-time; дальнейшая оркестрация без polling требует отдельной проверки release provenance, не менять контракт без доказательств.

## Формат измерения каждого пакета
| Поле | База | Кандидат |
|---|---|---|
| sourceSHA Builder / Studio, profile, toolchain, runner image | записать | записать |
| PR / Main / Native / Production run URL | записать | записать |
| runner-minutes (Windows / Linux) | 55:56 Native Windows | NOT RUN |
| ожидание Fast (Windows) | 44:38 | NOT RUN |
| Builder release compile (PR / Main) | 118 / 177 с | NOT RUN |
| cache hit/miss + причины, restore/save bytes/time | собрать | NOT RUN |
| C++ objects, Rust compilations, link/download count | собрать | NOT RUN |
| ABI/pin, SHA-256, GUI launch, Source Guard | PASS по базе PR #103 | NOT RUN |
| холодный / тёплый / новый SHA / новый worktree / offline / tamper | сравнимые входы | NOT RUN |

Следующий этап активируется после получения фактических результатов первого; Main и Stable/Preview не изменять до отдельного решения владельца.

## Приёмка этапа 1 — 31.12.2026
HEAD 6e3e965af21d8b636a02122e7b1341a324efd26d. [Fast PASS](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53019435815), release Builder compile SKIPPED (0 с); [Native PASS](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53019435889), 8/8 jobs. Ubuntu producer 379 с. Шесть Windows jobs 426+326+455+492+486+448=2633 с (43:53), ожидание Fast 0 с. База 3356 с; экономия 723 с (21,5%), но состояния кэша различны. [Stable 038 job](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53019435889/job/164171640845): оба exact cache miss (components и cargo), restored=False, новый кэш сохранён. Main import физически не проверен: main/merge запрещён. Этап 1 PR PASS, Main acceptance WAIT.

## Этап 2 — первый реализованный слой Unified Cache
- Локально Builder передаёт только проверенному адаптеру Stable Runtime 038 путь `cache/components-v1` из собственного config root. CAS: sha256/<prefix>/<digest>, SHA-256 + размер из неизменённого pin 038; отдельные файлы копируются, не hardlink. Приоритет существующих локальных cache/candidate/binaries сохранён, затем shared CAS, затем прежний download. При отсутствии валидного офлайн-источника отказ. Запись через временную копию с проверкой SHA, атомарное размещение, OS per-key lock с ограниченным ожиданием; symlink/reparse отклонены, повреждённый blob сохраняется .bad-*. Старые кэши не удалены. Не распространять на произвольные DLL, Shader или Legacy C++.
- CI: прежний combined cache только restore (миграция), отдельный exact Cargo target и отдельные download cache npm/Cargo по lockfile digest с restore-prefix, без SHA Studio. Cargo lock digest учитывает все отслеживаемые Cargo.lock. npm/Cargo проверяют зависимости через штатные lockfile-механизмы; компилированный target не переносится между несовместимыми SHA. Runtime CAS между профилями 038 — по закреплённому manifest, каждый blob сверяется с pin при использовании. Ни один receipt или Release Gate не ослаблен.
- Локально синтетические тесты 21/21, включая новый worktree offline, tamper, карантин, параллельную публикацию и reparse. Windows CI ожидается. Полное унифицированное хранилище Desktop/Frontend и Runtime иных pin, сбор статистики размеров/TTL и физическая приёмка остаются OPEN; данный пакет — первый слой, не закрытие всей архитектуры.
- Следом этап 3: подтвердить отличия Cargo/Ninja fingerprint при различных worktree и совместимости MSVC/sccache. Не включать неподтверждённый C++ compiler launcher и не менять Shader Freeze.
