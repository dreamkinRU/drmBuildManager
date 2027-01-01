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

## Этап 3B — Path Acceptance PASS
HEAD 558bc1ad7e8844f38d01acb302b51748fc8d4822: [Fast PASS](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53032097519), [Native PASS](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53032097601), [cpp-shadow PASS](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53032097518), [log](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53032097518/job/164210770836). Cold 0/1, cross-root 1/0 47 мс, new priority header 0/1 78 мс, реальные EXE PASS. В совокупности с предыдущими измерениями: C++ direct=false и scoped basedirs работают для проверенных сценариев; Rust remap + verbatim env deps работает в fixture, но не доказывает безопасность произвольных proc macros.

## Этап 3C — Native Integration (экспериментальный opt-in)
- BuildManager: только точный Legacy pin b9e752160bf4fb784482c0ff607b451ec7c1312b, release Cargo build/test, worker/desktop; не применять к модульным Runtime/Shader, fetch, metadata, debug. Включение DBM_NATIVE_COMPILER_CACHE=1; отсутствие sccache 0.23.0, несовместимая конфигурация или занятый lock — прежний маршрут с диагностикой. Не устанавливать программу по сети; искать в dependencies/sccache или проверенном PATH. Existing wrappers не подменять.
- Новый дисковый cache/native-compiler-v1/objects (локальный, 8 GiB предел только нового кэша), отдельный конфиг, файл межпроцессной блокировки. Удаление прежних кэшей запрещено. Уникальный локальный порт каждого шага и сервер в Windows Job Object, статистика до закрытия Job. Не подключать удалённый cache или пользовательский default server. Rust в production candidate пока strict paths; проверенный synthetic remap не включать автоматически до аудита скрытых зависимостей. C++ launcher только release worker, SCCACHE_DIRECT=false, scoped root через cmake -E env, SDK/registry не нормализовать. Не менять GGML_CCACHE=OFF, glslc и Shader Freeze.
- Изолированный target .dbm-vk/c1 внутри уже разрешённого generated дерева, старый .dbm-vk не очищается; CMake migration и Ninja delta используют фактический target. После успешного линкования worker переносится в неизменённый выход профиля, SHA-256 проверяется. При opt-out старый target не содержит новый launcher. Desktop Rust сохраняет штатный target.
- В существующем Studio Production только событие product-acceptance включает opt-in, устанавливает закреплённый sccache и требует фактические запросы C++/Rust и проверенную копию worker, не только готовый EXE. Release gates не удалены; GitHub архив нового кэша пока не сохраняется во избежание вытеснения существующих caches до замера размера/квоты. Windows product acceptance WAIT, физическая Windows 10 WAIT. Rust unit tests добавлены, локального rustc в текущей среде нет; проверка компиляции через Fast обязательна.

## Этап 3C — приёмка Legacy и ограничение замера

HEAD 55d8f903d7b96bd91bda4d1e6ff860ad71cb9aec: [Fast PASS](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53032796418), [Native PASS](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53032796191), [Probe PASS](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53032796228), [Production PASS](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53034402171), [evidence](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53034402171/artifacts/18358979093).
Пять gates PASS; физическая GPU-приёмка не входит в Builder CI. Первая GUI-сборка 590,106 с, повторная 339,047 с, 2 потока CI. В первой сборке 742 запроса sccache, 270 C/C++ MISS, 374 Rust MISS, 0 HIT. В прежнем workflow повторный запуск не наследовал DBM_NATIVE_COMPILER_CACHE и параметры первой сборки: разница времени 42,5% не доказывает эффективность sccache.

## Этап 4 — Dependency Intelligence и сопоставимая телеметрия (кандидат)

- Сохраняются существующие компонентные ключи, точные входы, хеши выходов и полный fingerprint инструментов. Для зависимости frontend используется хеш проверенных выходов, а не всего receipt. Для native Runtime/Worker/Shader сохраняется полный контракт входов и результатов: изменение ABI или неизвестной зависимости не скрывается даже при прежних байтах. Заголовок drm-shader-loader.h теперь учитывается Runtime и Shader. Это консервативная инвалидация, не доказательство стабильности ABI.
- Сверяется состав факторов receipt и его ключ; при повторном выполнении Production receipt инвалидируется до команды, без удаления проверенных выходов. Изменение формата ключа зависимостей может вызвать однократную повторную сборку потребителей; существующие Cargo/CMake и compiler caches не очищаются.
- Production устанавливает и включает sccache на событиях product-acceptance, включая synchronize; повторная сборка получает те же параметры. Отдельный native-regression остаётся прежним. Новый compiler-sessions.json агрегирует отдельные сессии из first-build.log и repeat-build.log, включая повторные попытки, пропуски статистики и неизвестные категории. Нулевые счётчики default server не учитываются. Отсутствие статистики не считается нулём.
- Проверены 6 синтетических тестов Python и синтаксис YAML. Rust unit tests добавлены, Windows CI нового кандидата NOT RUN. Физическая приёмка NOT RUN. Независимая компиляция Shader не заявляется. Полная межревизионная совместимость инструментов и экономия runner-minutes остаются OPEN.

## Физическая приёмка кандидата (Windows 10)

1. В отдельной рабочей копии Builder проверить git diff, выполнить python tools/performance/compiler_session_report.py --self-test и cargo test --locked --manifest-path portable-next/Cargo.toml. Не запускать cargo clean. Не изменять Studio, установку Builder или пользовательский PATH.
2. После успешных тестов и одного CI нового HEAD скачать принятый EXE и манифест из артефактов именно этого run. Сверить SHA-256 и source SHA. Не использовать старый Production PASS как доказательство работы нового патча.
3. Распаковать кандидат в отдельную папку, не поверх установленного Builder. Проверить наличие sccache 0.23.0 из доверенного источника, использовать DBM_NATIVE_COMPILER_CACHE=1 только в текущем PowerShell для закреплённого Legacy pin. При отсутствии инструмента записать BLOCKED; не очищать старые кэши.
4. На отдельном разрешённом тестовом checkout измерить первый запуск, немедленный повтор, новый каталог и offline при уже подготовленных зависимостях. Проверить сохранность исходников и кэшей, GUI, Stop, SHA-256 EXE, реальные C/C++/Rust запросы и отсутствие повторной работы при Smart Skip. Не менять исходники drmLLMstudio; UI-only, ABI и tamper проверять в синтетических fixtures либо отдельно разрешённой временной копии. Не повреждать рабочий кэш.
5. Зафиксировать точный HEAD, профиль, инструменты, время по шагам и hit/miss вместе с логами. Отдельно указать отсутствие компиляций или отсутствующие замеры. Без физического результата не выставлять PASS.


### Этап 3C — стоимость CI и совместимость существующих кэшей

По журналам HEAD `66e6bd4`: Fast 53052534289 PASS, Native 53052534284 8/8 PASS,
Probe 53052534287 PASS, Production 53052534360 FAIL после успешного запуска Studio.
Шесть Native jobs: 21:59 против 9:00 на 55d8f903; суммарное время всех jobs 53:48,
включая ожидание Fast на двух runners 17:21. Это не данные биллинга.
Production evidence 18365224858: 100,847 с, Ninja 0 новых объектов из 286,
GUI PASS, Worker SHA-256 проверен; Cargo Desktop 56,25 с, повторный запуск не измерен.
Причина отказа — требование ненулевых запросов C++/Rust при уже готовом target.

Пакет исправлений:
- Приёмка различает реальные запросы sccache и доказанный Ninja Zero Objects;
  ненулевые запросы не создаются искусственно. Rust Fresh и некэшируемые вызовы
  маркируются отдельно, не считаются hits. SHA-256 Worker и пять Product Gates сохраняются.
- Native: точный ключ сохраняется; fallback только на тот же профиль, исходный SHA,
  образ runner, архитектуру и Node. Старые receipts проходят SHA-256 и повторный граф,
  не являются новой приёмкой и не включают offline/Zero Rebuild принудительно.
  Старый объединённый кэш нужен только при отсутствии отдельного Cargo target.
- Production: отдельный дешёвый Linux resolver освобождает Windows runner до готовности
  Fast. Ожидание на Linux пока сохраняется у Native и Production: перенос запуска
  на workflow_run требует отдельного перехода через default branch и проверки
  существующего Release Gate. В рамках Draft не подменяем provenance.
- Legacy Desktop: сгенерированные входы сверяются полным набором SHA-256.
  При изменении timestamps остаются свежими, обновлённый manifest используется
  только последующей сборкой; кэш target v7 записывается только после пяти gates,
  v6 доступен для восстановления по точному старому ключу. Это миграция без удаления.
  Desktop Zero Rebuild ещё требует фактического подтверждения.
- Один новый HEAD / один автоматически запущенный цикл CI. Никаких дополнительных
  диагностических workflows, повторов зелёных CI, слияния или публикации.


### Совместимость с актуальной ревизией Studio 0.1.50
Физическая приёмка владельца выявила блокировку профиля для `cd01aae13c30ca8f9d73733bcb77b3a62deaa454` (main) при рабочем `b90750bea8c82ed9b0a872ca03b8254a9f162421` (0.1.48). Причина — общий Git blob workflow desktop-candidate.yml. Сравнение двух точных SHA: девять однострочных условий запуска jobs изменены; остальной workflow идентичен. Пять остальных входов рецепта совпадают по Git blob, tauri.conf.json сохраняет frontendDist и externalBin. История Runtime 0.1.38 является предком целевого main. Тег v0.1.50 указывает на другой SHA, поэтому main проверяется как development profile, не как релизный тег.

Граница исправления: точный прежний workflow blob остаётся Fast path. При отличии вычисляется SHA-256 только после исключения однострочных условий уровня jobs, не условий шагов. Остальной текст, runner, шаги, env и команды остаются закреплёнными. Контроль остальных входов, точного SHA, версии, истории origin/main и Runtime 7/7 не изменён. Непроверенные команды по-прежнему блокируются. В существующей dev-ячейке Native Matrix проверяется актуальный cd01aae1 вместо предыдущего dfdb62d4; число конфигураций не увеличивается. Физический результат 0.1.50 ещё не подтверждён.

### Приёмка поверх существующей установки (01.01.2027)
Владелец обнаружил несовпадение встроенного `stable_runtime_038_v2.py` после замены EXE: список профилей целиком блокировался. Встроенные файлы восстанавливаются только из текущего EXE, старые байты сохраняются в уникальной папке `.dbm-backup-*`; повторный запуск не создаёт лишних копий. Ссылки/reparse points отвергаются, пользовательские профили и кэши не мигрируют. Проверенные динамические профили сохраняют строгую проверку.
Кнопка «Обновить рабочую копию» предлагает явное переключение чистой папки на выбранную удалённую ветку origin. Старая ветка не удаляется, локальная целевая ветка не сбрасывается, только fast-forward; теги и грязная папка не переключаются. Source Guard и Release Gate без изменений. Физическая приёмка владельцем после CI: заменить EXE в существующей установке, проверить сохранение резервного файла, путь G:\\Mega\\git\\drmLLMstudio, main и SHA cd01aae13c30, собрать и запустить, повторить сборку без удаления кэша.

### Физическая приёмка: единое определение чистой папки (01.01.2027)
На установленном кандидате `3bccbef` профили успешно подготовлены, но карточка «Чистая рабочая копия» противоречила запрету переключения. Причина — дублирующий сырой `git status`, не применяющий список разрешённых незарегистрированных результатов сборки Source Guard. Переключение теперь использует тот же `inspect`/Source Guard, что и карточка; отслеживаемые изменения и неизвестные файлы по-прежнему блокируют операцию. Git switch и fast-forward выполняются без force и с `--no-overwrite-ignore`. Существующая регрессия расширена четырьмя реальными путями generated, сохранением их байтов и запретом перезаписи при конфликте. Физическая приёмка установленного исправления ещё предстоит.

### Доставка кандидата через штатную кнопку
Владелец требует только штатное обновление приложения, без ручной замены EXE. Цель `0.1.42` синхронизирована в Cargo.toml, Cargo.lock, tauri.conf.json и candidate-version.txt. После PASS точного кандидата владелец разрешил слияние PR #106; Protected Preview выполняется из main, после Main Fast, проверки точного артефакта и SHA-256, CAS текущего манифеста и отдельного согласия на публикацию. Stable 0.1.38 сохраняется. Физическая приёмка смены ветки поверх установленного приложения остаётся обязательной.
