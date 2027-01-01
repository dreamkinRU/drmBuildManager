# Live DEV A2 — Git, inputs и локальный pipeline

База сравнения: `bbbfc1ef7ef27a1d436820fe985b52201a17e952` (`origin/develop`). Область ограничена получением ревизии, проверками worktree, чтением compile inputs, ожиданием дочерних процессов и диагностикой этих операций.

## Карта операций до/после

Строки описывают вложенные сценарии и **не суммируются** в общий выигрыш.

| Операция | До | После | Устранено Git-вызовов |
|---|---:|---:|---:|
| Полная clean/detached/SHA проверка worktree | 3 | 1 | 2 |
| Builder no-op poll | 5 | 3 | 2 |
| Initial fetch fixture без `core_key` | 11 | 7 | 4 |
| Initial fetch плюс tree SHA для `core_key` | 12 | 7 | 5 |
| `prepare_build_workspace`, тот же SHA | 7 | 2 | 5 |
| `prepare_build_workspace`, fast-forward | 9 | 4 | 5 |
| `prepare_build_workspace`, новый worktree | 4 | 2 | 2 |
| SHA, commit date и tree SHA для revision/identity | 3 | 1 | 2 |
| Полный `ls-tree` и повторный список путей для initial revision | 2 | 1 | 1 |

Дополнительно:

- `core_key` переиспользует tree SHA той же fetched revision вместо повторного `rev-parse`; post-build проверка HEAD, clean state и полного набора inputs сохранена.
- Immediate current/published проверка одного и того же Studio worktree внутри одного poll выполняется один раз. Target worktree после `ls-tree` по-прежнему проверяется заново.
- Каждый Rust module и `tauri.conf.json` читаются один раз вместо двух: те же байты используются для SHA-256 и разбора. Timestamp-based cache не добавлялся.
- Cargo и health wait используют `wait_process_slice`: на Windows ожидание дескриптора завершается при выходе процесса вместо обязательной дополнительной паузы 100 мс.

## Сохранённые гарантии

- `status --porcelain=v2 --branch -z` проверяет `branch.oid`, точный ожидаемый SHA, `(detached)` и все tracked/untracked/ignored записи. Разрешены только прежние четыре untracked Tauri schema path; tracked-изменения и unknown files fatal.
- `fetch`, `merge-base --is-ancestor`, detached checkout и clean worktree requirements не ослаблены. Force, reset, clean, stash и удаление пользовательских изменений не добавлялись.
- SHA/date/tree читаются из одного `FETCH_HEAD^{commit}`. Для build worktree tree SHA принят только после проверки того же commit SHA; inputs после Cargo вычисляются заново.
- Алгоритм выбора Core, cache keys, правила EXE reuse, publication и restart не изменялись. SHA-256 built/staged/candidate EXE не удалялся.
- Cargo profile, linker, compiler flags, CSS/HMR mechanism и existing caches не изменялись. Новых видимых консольных окон нет.

## Диагностика

`StageMetric` additive поля `networkMs` и `localMs` сохраняют обратную совместимость со старым JSON:

- `durationMs` — полное время этапа;
- `networkMs` — только `git fetch`;
- `localMs` — resolve SHA, status, worktree, ancestry, diff и локальная обработка очереди.

`git.poll` записывает no-op poll отдельно и не заменяет исходный `git.revision` принятой ревизии. `git.queue` получает те же два раздельных показателя. Панель «Производительность DEV» показывает сеть и локальное время рядом с общей длительностью. Независимое округление может дать расхождение суммы на 1 мс; вложенные этапы по-прежнему нельзя суммировать.

## Измерения на Linux fixture

Порядок before/after чередовался. Clean и metadata — 60 итераций, no-op — 30; remote был локальным, поэтому это **не замер сети GitHub**.

| Command sequence | Вызовы до → после | Медиана до | Медиана после | Изменение |
|---|---:|---:|---:|---:|
| Clean worktree | 3 → 1 | 75,956 мс | 32,058 мс | −43,898 мс |
| SHA/date/tree metadata | 3 → 1 | 74,247 мс | 26,730 мс | −47,517 мс |
| No-op poll commands | 5 → 3 | 174,232 мс | 138,408 мс | −35,824 мс |

Класс доказательств: **REAL** для выполненных Linux command fixture и source harness, **SYNTHETIC** для Tauri/Windows stubs. Это не физические Windows-замеры и не подтверждение цели «3,4 с → около 1 с».

## Проверки

- Production `dev_mode.rs` в isolated Linux harness: **30/30 PASS**, включая exact Git-call counts, Unicode paths, dirty/detached/SHA refusal, worktree reuse, latest-wins, Studio contract, restart/rollback и cache tampering.
- `dev_archive.rs`: **6/6 PASS**, включая сохранение `git.poll` без замены исходного `git.revision`.
- `dev_performance.rs`: **5/5 PASS**, включая `networkMs/localMs` и loading old metrics.
- `node --check portable-next/ui/app.js` и три DEV UI test files: **44/44 PASS**.
- `cargo metadata --no-deps` и `git diff --check`: **PASS**.
- `node --test tools/qa/drm-acceptance.static.test.mjs`: **23/24 PASS**; `#23` падает на pristine `origin/develop` с тем же результатом 23/24 из-за ожидания `Author handoff` в неизменённом `TEAM_PROTOCOL.md`, регрессией этого diff не является.
- Real `cargo check --target x86_64-pc-windows-msvc --tests --locked`: **BLOCKED** в `tauri-winres`, `NotAttempted("llvm-rc")`, до compilation product crate. Windows 10/WebView2, physical Cargo и network GitHub: **NOT_RUN**.

## Неподтверждённые цели и пересечения

- Ускорение пользовательского Windows pipeline с 3,4 с до примерно 1 с, физический `candidate.publish`, реальный Cargo warm time и восстановление после сетевой ошибки на Windows не измерялись.
- Копирование unchanged Studio v1 files и кэширование digest по timestamp не добавлялись; current contract v2 использует clean worktree без полного копирования source.
- Возможное пересечение с A1 ограничено общим `dev_mode.rs` и additive diagnostic payload; семантика Core candidate selection и EXE reuse не менялась. С A3 пересечений нет: profile/linker/compiler flags не тронуты.
