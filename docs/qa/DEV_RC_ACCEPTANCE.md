# DEV → RC: единый QA-сценарий Builder и Studio

Область: issue `dreamkinRU/drmBuildManager#109`, агент A4. Сценарий `tools/qa/drm-acceptance.ps1` предназначен для Windows 10 x64 и проверки на AMD RX 7800 XT. Один и тот же файл используется в обоих репозиториях; корни Builder и Studio передаются явно или определяются по соседним checkout.

## Границы безопасности

- По умолчанию выполняется только `PLAN`: продуктовые действия отсутствуют, все десять `productGates` имеют статус `NOT_RUN`, код выхода — `2`.
- `SELF_TEST` создаёт временные Git/file fixtures только под системным `%TEMP%` и удаляет только каталог с проверенным маркером `fixture-owner.json`. Перед recursive removal повторно проверяются root, marker и их existing ancestors на reparse point. Отдельный `reparse-guards` fixture проверяет ancestor junction, overlap с `ProtectedPath`, root и marker junction; Fixture PASS не закрывает продуктовый gate.
- `PHYSICAL_PREFLIGHT` только читает hardware, Git identity, SHA-256 артефактов и snapshots защищённых путей. Он не запускает EXE, inference, компилятор, установщик, workflow, публикацию или сетевую операцию. Даже при `preflightStatus=PASS` продуктовая приёмка остаётся `NOT_RUN`, код выхода — `2`.
- Сценарий не очищает кэши, не меняет `main`, Stable/Preview, Runtime/Shader, настройки и пользовательские данные. `OutputDirectory` обязан находиться вне обоих checkout и не пересекаться с `ProtectedPath`. Reparse point отклоняется в каждом существующем ancestor до и после `New-Item`; та же проверка применяется к atomic write, snapshot и artifact paths.
- Полный цикл RC открывается только прямой командой владельца `Готовим релиз`. Строка в documentation, PR или скрипте самой по себе такой командой не является.
- В отчёты нельзя помещать токены, секреты, приватные пользовательские данные и полные частные пути. Перед публикацией пути redact, а SHA-256 и идентификаторы ревизий сохранить.

## Требования

- Windows 10 x64, Windows PowerShell 5.1; для аппаратной приёмки — видимая в Windows AMD RX 7800 XT и установленный драйвер.
- Git с поддержкой `worktree` и `branch --show-current` для `SELF_TEST`.
- Node.js 22 только для статических контрактных тестов; этот runtime уже используется проектами. Установка дополнительных компонентов сценарием не выполняется.
- Для физической части: точные Portable EXE Builder/Studio, фиксированный GGUF и prompt, отдельные DEV-данные. Stable и рабочие пользовательские данные не использовать как fixture.

## Запуск

Из корня любого из двух репозиториев:

```powershell
powershell -NoProfile -File tools/qa/drm-acceptance.ps1
```

Это `PLAN`, код выхода `2` означает `NOT_RUN`, а не ошибку парсинга. JSON выводится в stdout. Необязательный `-OutputDirectory` сохраняет тот же отчёт вне checkout.

Безопасные повторяемые fixtures и synthetic baseline:

```powershell
powershell -NoProfile -File tools/qa/drm-acceptance.ps1 -SelfTest -Repeat 3 -OutputDirectory "$env:LOCALAPPDATA\drm-qa\self-test"
```

Код выхода `0` здесь означает только `status=PASS` для fixture suite. Поля `productAcceptance` и `physicalAcceptance` при этом остаются `NOT_RUN`. `baseline.durationsMs`, `minMs`, `medianMs`, `maxMs` измеряют synthetic fixtures, а не скорость Builder, Studio, компиляции или inference.

Статические контракты без PowerShell runtime:

```powershell
node --test tools/qa/drm-acceptance.static.test.mjs
```

Read-only аппаратный preflight после прямой команды владельца:

```powershell
powershell -NoProfile -File tools/qa/drm-acceptance.ps1 `
  -PhysicalPreflight `
  -OwnerCommand 'Готовим релиз' `
  -BuilderRoot 'C:\src\drmBuildManager' `
  -StudioRoot 'C:\src\drmLLMstudio' `
  -BuilderExe 'C:\acceptance\builder\drmbuildmanager.exe' `
  -StudioExe 'C:\acceptance\studio\drmLLMstudio.exe' `
  -ModelPath 'C:\acceptance\model\reference.gguf' `
  -ProtectedPath 'C:\acceptance\cache','C:\acceptance\stable-data' `
  -OutputDirectory 'C:\acceptance\evidence'
```

`PhysicalPreflight` требует точную owner-команду, Windows 10 x64, RX 7800 XT, оба Git root, три артефакта и минимум один `ProtectedPath`. Он фиксирует SHA-256 и digest snapshots, но не выполняет промежуточных продуктовых операций; его `unchangedDuringPreflight` не доказывает сохранность после ручных шагов. Для этапа после ручных шагов нужен отдельный запуск и независимое сравнение отчётов.

Коды выхода: `0` — только успешный `SELF_TEST`; `1` — `FAIL` harness/preflight; `2` — `NOT_RUN` для `PLAN` и полной продуктовой приёмки, включая успешный read-only `PHYSICAL_PREFLIGHT`.

## Десять gates и требуемые доказательства

| ID | Что автоматизировано сейчас | Что требуется для продуктового PASS | Текущий продуктовый статус |
|---|---|---|---|
| `baseline-speed` | Repeat, Stopwatch, min/median/max для fixtures | Два сопоставимых warm-журнала с одинаковыми EXE SHA-256, source/profile SHA, настройками, кэшем и оборудованием; отдельно profileMs, click-to-window, wall time | `NOT_RUN` |
| `worktree-isolation` | Временные source/worktree, dirty sentinel, независимые HEAD | Фактический отдельный worktree; исходный dirty checkout и его SHA до/после без изменений; запись в worktree не попадает в source | `NOT_RUN` |
| `cache-preservation` | Рекурсивные SHA-256 fixture cache до/после Git-операций | Snapshot реальных выбранных кэшей до/после; отсутствуют clean/GC/удаления и неожиданные downloads; неизменные Stable/данные | `NOT_RUN` |
| `ui-update` | Atomic `ready.json`, сохранение `last-good` | Реальное окно Builder/Studio; смена SHA/CSS/JS; при ошибке предыдущий вид остаётся; время получения и применения не суммируются | `NOT_RUN` |
| `state-preservation` | Hash state fixture и restored copy | Настройки, активный раздел, панели, черновик и чат после безопасного перезапуска; отдельные DEV-данные не смешаны со Stable | `NOT_RUN` |
| `failure-recovery` | Backup restore readback; interrupted payload сохранён | Контролируемое прерывание на disposable copy, journal/backup, восстановление и независимый hash/readback; реальные данные не прерывать | `NOT_RUN` |
| `branch-switching` | Локальные base/feature, dirty switch rejected | `develop` и доверенный `feature/*`; точные SHA до/после; dirty switch отклонён без потери изменений; история не переписана | `NOT_RUN` |
| `zero-compilation` | Command log отклоняет compiler/build commands | Warm и UI-only receipts с нулём лишних C++/Rust compile; cache hit подтверждён журналом. Runtime/Shader без отдельного разрешения не собирать | `NOT_RUN` |
| `windows-rx-acceptance` | Read-only inventory Windows/GPU и hashes | Фактические Windows 10 build, CPU/RAM, RX 7800 XT/driver, Vulkan backend, фиксированные GGUF/prompt, tokens/s, VRAM и завершённый ответ | `NOT_RUN` |
| `independent-review` | REVIEW schema и ownership fields | Независимый лид проверил exact HEAD, diff, команды, результаты, времена и риски; self-acceptance не засчитан | `NOT_RUN` |

## Ручной физический checklist

Эти шаги сценарий намеренно не имитирует. Выполнять их можно только в разрешённом RC-цикле и на отдельных тестовых данных.

1. Зафиксировать base/head SHA обоих репозиториев, EXE SHA-256, профиль, модель, prompt, версии инструментов, ОС и GPU. Выполнить два сопоставимых warm-запуска и сохранить raw logs.
2. Создать sentinel в исходном dirty checkout, открыть отдельный clean worktree и проверить независимые HEAD. После операции сверить sentinel, status и SHA исходника.
3. Снять рекурсивные SHA-256 выбранных кэшей и Stable/DEV-данных до начала. Не выполнять clean/GC. После шагов снять повторный snapshot и объяснить каждое отличие.
4. В открытом DEV-окне проверить CSS и JS обновление на доверенной `feature/*`. Отдельно вызвать ошибку на disposable fixture и убедиться, что предыдущая полностью собранная страница не заменена частичной.
5. Заполнить тестовый черновик, чат, активный раздел и панели; безопасно перезапустить; сверить восстановленное состояние и отсутствие записи в Stable.
6. На disposable copy смоделировать прерывание после staging/backup. Сохранить raw log и payload, выполнить штатное восстановление, независимо проверить hashes и повторный запуск. Не отключать питание и не прерывать реальную пользовательскую операцию.
7. Переключить отдельную сессию между `develop` и доверенной `feature/*`; сверить full SHA и branch readback. Попытка dirty switch должна быть отклонена с сохранением файла.
8. На unchanged warm inputs и отдельном UI-only изменении сверить receipts и счётчики компиляции. Отсутствие статистики отмечать `UNKNOWN`, не нулём. Новая компиляция Runtime/Shader требует отдельного разрешения.
9. На реальной Windows 10 + RX 7800 XT выполнить разрешённый Vulkan inference с фиксированным GGUF/prompt. Записать backend, tokens/s, VRAM, длительность и завершённый ответ. Inventory GPU без inference не закрывает gate.
10. Передать лиду exact HEAD, diff, сырые доказательства, команды, длительности, `PASS`/`FAIL`/`BLOCKED`/`NOT_RUN` и риски. Интеграция возможна только после независимого REVIEW; merge/publish этим сценарием не выполняются.

## Формат доказательств

Каждый продуктовый результат должен содержать `id`, `status`, `head_sha`, `base_sha`, `startedAt`, `durationMs`, `command`, `exitCode`, `artifacts` с SHA-256 и `evidence` со ссылкой на raw log. Неизвестное время или счётчик — `null` плюс причина, не `0`. `SKIPPED` не считать `PASS`, результат другого HEAD — `STALE`, отсутствующий обязательный gate — `NOT_RUN` или `BLOCKED`.

Итоговый отчёт лиду находится в `docs/qa/DEV_RC_REVIEW.md`; exact head SHA публикуется в PR и issue REVIEW для соответствующей ревизии, чтобы отчёт не содержал самоссылающийся SHA.
