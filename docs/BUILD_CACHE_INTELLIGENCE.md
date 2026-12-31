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

## Приёмка этапа 2 — GitHub Actions, 31.12.2026
HEAD ed8392b64904abffa6857b317090f83aa36f482a.
- [Fast PASS](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53023259854); [Native PASS 8/8](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53023259844); [Production SKIPPED](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53023259856). Шесть Windows jobs: 218+247+239+258+220+182=1364 с (22:44), против 2633 с этапа 1 (43:53). Разница 48,2% не является изолированным эффектом CAS: исходные состояния кэшей различны. Producer 559 с, staging 22 с.
- [Stable 038](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53023259844/job/164185668747): восстановлен старый combined cache (~491 MB); новые ключи npm/Cargo/target/Runtime CAS — cold miss. Новый isolated target сохранён. Другие jobs конкурировали за одинаковые immutable keys; [job dfdb62](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53023259844/job/164185668885) фактически сохранил Runtime CAS, npm download и свой Cargo download. Остальные четыре разных Cargo download keys также сохранены. Повторное межревизионное восстановление новых ключей ещё не доказано. Успешные CI не перезапускались вручную.
- [Fast job](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53023259854/job/164181409742): точный Builder EXE и target — miss, восстановлен старый кэш ~482 MB; release compile 143 с, новый EXE/target сохранены; sccache 0 hits / 0 misses. Это не доказательство отсутствия компиляции: требуются данные о cacheable и non-cacheable вызовах.
- Статус: первый этап Unified Cache PASS на PR, full CAS и межревизионный warm restore OPEN. Физический Windows 10 — NOT RUN.

## Этап 3A — измерительный контур Native Compilation
- Отдельный Windows workflow с ограниченными правами, pinned Rust 1.100.1, MSVC x64/SDK, sccache. Изолированное временное хранилище и отдельный сервер; ни один предыдущий cache, target, worktree или release не удаляется. Продуктовые профили, Shader Freeze и Release Gate не изменены.
- Матрица C++: cold, warm с принудительным удалением только fixture object, новый абсолютный путь, изменение header/flags, режим /Z7. Проверка реальным линкером и запуском EXE с ожидаемым результатом. Матрица Rust cargo: cold/warm с отдельным чистым target, новый путь, изменение исходника и flags; offline/locked, Cargo fingerprint log, проверка rlib через реальный consumer. CMake/Ninja: configure отдельно, cold/warm/UI-only/header change, число объектов из .ninja_log и причины из -d explain, реальный EXE.
- Требуемый результат: cold miss, warm hit, изменённый вход miss, правильный EXE, Ninja 2/0/0/1 объектов. Cross-worktree и /Z7 — наблюдение, не выдавать miss за успешное переиспользование; необходимо проверить совместимость абсолютных путей. JSON evidence публикуется даже при отказе после запуска измерения.
- Это синтетический эксперимент, не реальная сборка Studio. Следующий пакет 3B — при подтверждённой совместимости подключить launcher только к проверенному маршруту Legacy, измерить настоящий Cargo/CMake/Ninja с тем же SDK/toolchain в новом worktree/версии. Нельзя обещать ноль C++ объектов после UI-only в реальном Studio до этой приёмки.
- Классификатор разрешает наследование прежней продуктовой приёмки только для двух новых изолированных диагностических файлов; изменение профиля/исходников по-прежнему требует сборки. 16/16 локальных classifier regressions PASS, 2/2 проверки парсера статистики PASS; Windows probe WAIT.

## Этап 3A — фактические результаты Windows, 31.12.2026
[Compiler probe PASS](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53026022935), [job log](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53026022935/job/164190608338), [evidence artifact](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53026022935/artifacts/18354083159). HEAD 1e60e1d36cfcfa9e8a9f0537c5f58638536be374. MSVC 14.52.37025 x64.
| Сценарий | Hits | Misses | ms |
|---|---:|---:|---:|
| C++ cold |0|1|4875|
| C++ warm (объект удалён)|1|0|16|
| C++ new worktree|0|1|93|
| C++ header change|0|1|78|
| C++ flags change|0|1|94|
| C++ /Z7 warm|1|0|31|
| Rust cold|0|1|485|
| Rust warm (target удалён)|1|0|172|
| Rust new worktree|0|1|266|
| Rust source change|0|1|234|
| Rust flags change|0|1|235|
Ninja 2/0/0/1 объектов, реальные consumer/EXE PASS. Абсолютный путь является подтверждённым фактором MISS в обоих тестах; не доказано, что он единственный. C++ cold включает startup, это не замер ускорения Studio. Следом remap/stable build root и реальный Legacy без ослабления ABI/SDK/Shader constraints.

### Побочный отказ CI: передача точного артефакта
[Fast FAIL](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53026022842), [лог](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53026022842/job/164190608463): scope reuse=true, EXE HIT, target HIT (~361 MB, лишний при inherited regression). Артефакт ID 18355001549 успешно финализирован в 19:33:48.696Z, запрос по имени спустя ~0,16 с завершился Artifact not found; вероятна задержка видимости/lookup, не дефект компиляции. [Native FAIL](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53026022781) — зависимый producer не получил успешный точный Fast.
Исправление: передавать ID, проверять что он непустой и числовой, явные run-id/token, один повтор после 10 с только при неуспехе, отдельный readback и неизменённые SHA-256/PE проверки. Не восстанавливать и не сохранять target, когда проверенный EXE доступен и продуктовая регрессия унаследована. Не ослаблять любые gates. YAML/структурные проверки PASS, Windows CI исправления WAIT.

## Приёмка исправления передачи артефакта
HEAD 9c64c73ab3284fc0a31e75a40b93d95517d0b8b6: [Fast PASS](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53026432815), [Native 8/8 PASS](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53026432834), [Probe PASS](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53026432829), [Production SKIPPED](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53026432901). [Fast job](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53026432815/job/164191965779): точный ID 18355635480 скачан с первой попытки, EXE v0.1.41 SHA-256 13D2CF1F5C1A61545BBA9D8D4A77E99458DB68A78FED1ADF32F82D202ED9A75D, target restore не требуется, наследована приёмка ed8392b. Повторный probe воспроизвёл cross-worktree MISS C++/Rust. 

## Этап 3B — Path Intelligence, проверка нормализации
- Зафиксирован sccache v0.23.0, фактически установленный в предыдущем Windows probe. [Документация версии](https://github.com/mozilla/sccache/blob/v0.23.0/docs/Configuration.md): SCCACHE_BASEDIRS задаёт корень для хеширования, но не гарантирует переписывание содержимого объекта. Не нормализовать SDK/компилятор, не включать глобально. Для Rust remap-path-prefix плюс VERBATIM_ENV_DEPS=CARGO_MANIFEST_DIR,CARGO_MANIFEST_PATH,OUT_DIR; proc macros и build scripts с неявными IO требуют отдельной проверки.
- Новый режим paths прежнего измерительного контура, baseline сохранён для воспроизводимости. C++: два корня, cold/warm cross-root, правка заголовка и флагов; CMake/Ninja два независимых build directories, реальный EXE, требуются два cache hit во втором. Для C++ /FC/__FILE__ сравнение с нативной компиляцией; если отличается — фиксируется unsafe и проверяется строгое отключение нормализации. Rust: два корня, remap, правильный consumer rlib, смена source/flags, переменная CARGO_MANIFEST_DIR должна остаться актуальной и дать miss при смене корня.
- Раздельные диагностические блоки продолжаются после отказа, результаты JSON сохраняются, обязательные отказавшие блоки делают CI красным. Не меняются Legacy, Shader Freeze, Release Gate, Source Guard и продуктовые кэши. Не выдавать synthetic PASS за Studio PASS. Python syntax/workflow YAML локально PASS; Windows PATH probe WAIT.
- Дальнейшая интеграция только по результатам: безопасное ограничение на режим Release, выбор compiler/SDK/ABI, явный локальный cache root и fallback без нормализации; реальный Legacy pinned profile с проверкой CMake/Cargo входов, Shader Freeze и неизменности исходников. Затем Dependency Intelligence и Efficiency Acceptance.

## Этап 3B — результаты первой нормализации, 31.12.2026
[Windows probe FAIL](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53030618971), [job log](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53030618971/job/164205841853), HEAD b4a1ae9368f2f19137f2f0bd85e5e7ac529ba930. [Fast PASS](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53030618991).
- C++ cold 0/1 3703 мс, cross-root 1/0 31 мс. После изменения header — ошибочный 1/0 (16 мс), gate остановил блок до линкования; фактическое содержимое stale object не проверено. CMake/Ninja во втором корне 2/0 (219 мс), EXE PASS.
- C++ /FC/__FILE__ во втором корне 1/0, но вывод отличается от uncached — подтверждена неправильная семантика runtime. Отключение basedirs: 0/1, строгий fallback соответствует uncached. **Глобальный C++ basedirs запрещён.**
- Rust cold 0/1 (625 мс), cross-root 1/0 (250 мс), source change 0/1 (312 мс), flags change 0/1 (312 мс), CARGO_MANIFEST_DIR verbatim 0/1 в каждом корне; реальный consumer PASS, корректный путь подтверждён. Не распространять на произвольные build scripts/proc macros без аудита.
- Следующий целевой режим cpp-safe: SCCACHE_DIRECT=false, то есть обязательный препроцессинг. [Документация sccache v0.23.0](https://github.com/mozilla/sccache/blob/v0.23.0/docs/Local.md) предупреждает о неполном учёте порядка поиска include в direct mode. Тест меняет header при одинаковом размере и mtime, затем создаёт новый заголовок с приоритетом над -I, сравнивает реальные EXE; также повторяет CMake и путь __FILE__ с проверкой строгого fallback. Rust evidence не перезапускается в новом диагностическом режиме. Сохраняется полный режим paths для воспроизведения отказа. До успешного доказательства Native Integration запрещён; даже если path-independent C++ PASS, путь-зависимый результат требует строго ограниченного режима, не общего переключателя.

## Этап 3B — direct=false: C++ проверка, 31.12.2026
[Windows C++ probe FAIL](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53030972128), [log](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53030972128/job/164207034938), HEAD d27cdeea99af271a12a9dae1646f43ecc15856aa. При выключенном direct mode: cross-root 1/0 46 мс, header same-size/mtime 0/1 94 мс, flags 0/1 110 мс, CMake cross-root 2/0 172 мс, реальные EXE PASS. /FC/__FILE__ второй root 0/1 110 мс, matches_uncached=true. **Два выявленных ранее дефекта не воспроизводятся при direct=false.**
Остался диагностический отказ: cpp-shadow-cold дал HIT (1/0) при корректном EXE. Он использовал тот же препроцессированный код, что и ранее проверенный C++ fixture; требование cold miss в уже заполненном кэше было некорректным. Следующий режим cpp-shadow изолирует только этот сценарий в свежем кэше и отличающемся содержимом (61 вместо 17); требует cold MISS, cross-root HIT, новое приоритетное include MISS и фактический результат 31. Ранее успешные C++/Rust измерения не повторяются в этом режиме. Продуктовая интеграция пока WAIT; shader и source guard unchanged.

## Этап 3B — устранение ошибки самого диагностического теста
HEAD 357fe1cc535ac9ca5f89a9597526805a11d40af7: [Fast PASS](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53031221207), [Native PASS](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53031221264), [cpp-shadow FAIL](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53031221178), [log](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53031221178/job/164207852696). Cold 0/1, cross-root 1/0, direct hits=0. Причина отказа: после изменения fixture на 61 проверка cross-root ошибочно ожидала прежнее значение 17; verify.exe exit 1 до добавления приоритетного заголовка. Исправлено единым original_value / shadow_value для генерации и проверок. Не считать незапущенный shadow-case PASS. Повторяется только целевой эксперимент, ранее доказанные Rust и C++ сценарии не запускаются вручную; продуктовые CI наследуются по проверенным входам. 
