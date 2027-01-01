# Получение исходников DEV

Этот этап добавляет отдельные команды для разработчика и ограниченный встроенный **Builder DEV: GitHub watch и CSS hot apply**. Они не меняют установленные Stable-приложения, профили, настройки обновлений, кэши или релизы. Браузерный просмотр и нативный DEV — разные режимы с отдельными данными.

## Встроенный Builder DEV: watch и CSS hot apply

В Builder выберите исходный репозиторий `dreamkinRU/drmBuildManager`, ветку `develop` или `feature/*` и нажмите одну кнопку **DEV**. Повторное нажатие останавливает DEV; из нативного DEV-процесса кнопка называется **Вернуться к Stable**. Поле ветки и кнопка **Сменить ветку** создают отдельную сессию другого агента, не перезаписывая предыдущую.

### Явное разделение области

- **Studio orchestration не входит в Builder-пакет.** `builder_origin` и `Session::create` по-прежнему принимают только `dreamkinRU/drmBuildManager`; Studio отклоняется. Нативное окно Studio, React HMR, сохранение чата/панелей и разделение frontend/Core принадлежат отдельному [A1 — drmLLMstudio#575](https://github.com/dreamkinRU/drmLLMstudio/issues/575). Команды `--studio` ниже относятся только к прежнему браузерному просмотру исходников, не к нативной оркестрации Builder.
- **Genuine JS/HTML hot reload без Core-компиляции не реализован.** Единственный hot-apply путь этого пакета — `style.css`. Изменения HTML/JS получают класс `frontend-core`, требуют точечную Builder Core-сборку и restart и явно обозначены как **не hot reload**. Поэтому пакет не заявляет complete Live DEV или полный frontend HMR.

1. **Режим DEV.** Stable-процесс остаётся активным до успешного health ack изолированного процесса.
2. **Выбор ветки.** Разрешены только `develop` и `feature/*`; `main`, `release/*` и Preview не являются источниками DEV.
3. **SHA, дата, версия.** Панель показывает полный source SHA, отдельный running SHA, дату коммита и версию из самого коммита.
4. **Отслеживание GitHub.** После завершения проверки следующая выполняется через 8 секунд. Повторный тот же SHA не запускает операцию.
5. **Изолированная копия.** Для пары origin+branch создаются отдельные bare-репозиторий, `data`, `logs`, `cache` и worktree на каждый SHA. Stable settings/projects/profiles не копируются.
6. **Защита dirty worktree.** Staged, unstaged, untracked и ignored-изменения останавливают использование копии. `reset`, `clean`, `stash` и force не выполняются.
7. **Классификация.** `frontend-css`, `frontend-core`, Core, metadata, CI и неизвестные входы различаются. После сбоя diff считается от последнего хорошего SHA, поэтому потерянные входы не пропускаются.
8. **CSS hot apply вместо полного frontend HMR.** `style.css` применяется опросом только внутри DEV без компиляции. HTML/JS встроены Tauri в EXE, поэтому класс `frontend-core` требует точечную Core-сборку и restart; genuine hot reload для них не заявлен и не проверен.
9. **Точечная Core сборка и restart.** Выполняется только `cargo build --release --locked` для Builder с отдельным `CARGO_TARGET_DIR`. Runtime/Shader не собираются. Новый процесс должен отправить health ack за 30 секунд; при ошибке он останавливается, а предыдущий процесс и verified EXE сохраняются.
10. **Переиспользование кэшей.** Cargo target кэша сессии сохраняется между ревизиями. Отдельный verified receipt связывает SHA, tree, rustc/cargo, recipe и SHA-256 EXE. Cache hit требует повторной проверки файла; Stable кэши не удаляются.
11. **Журнал и длительности.** `logs/dev.jsonl` и `core-*.log` хранят события и длительности. Отклик UI на принятие команды измеряется отдельно от сборки; целевой показатель ≤1 с до начала операции не является результатом физической приёмки.
12. **Остановка и Stable.** DEV останавливает watcher и завершает owned build. Возврат к Stable также требует health ack. При сбое возврата DEV остаётся доступным для повторной попытки, данные обеих сторон сохраняются.

`update.lock` запрещает одновременное обновление одной сессии. Stale lock после завершившегося PID сохраняется в `logs`, а фаза восстанавливается от `lastGoodSha`. Это локальный координационный маркер, не защита от постороннего доступа к каталогу; сессии держите в личном каталоге с ограниченной записью.

### Адресная проверка Rust и доверенная цепочка CA

В Linux sandbox штатная переменная Cargo `CARGO_HTTP_CAINFO` указала на доверенный CA-bundle песочницы; проверка TLS не отключалась и кэши не очищались. Для Windows MSVC target дополнительно использованы официальные `rustup target add x86_64-pc-windows-msvc`, компоненты `llvm-tools`/`rustfmt` и Debian `llvm-19` для `llvm-rc`. Итоговая команда:

```bash
CARGO_HTTP_CAINFO=/tmp/sandbox-proxy/sandbox-proxy-ca-bundle.crt \
RC_x86_64_pc_windows_msvc=/usr/bin/llvm-rc-19 \
cargo check --target x86_64-pc-windows-msvc --locked \
  --manifest-path portable-next/Cargo.toml
```

Результат — **PASS**, `Finished dev profile` за 1.73 s; остались два предупреждения build script `GNU compiler is not supported for this target`, ошибок кода нет. Команда `cargo test --target x86_64-pc-windows-msvc --locked --manifest-path portable-next/Cargo.toml dev_mode::tests --no-run` скомпилировала производственный и тестовый код, но линковка остановилась на `linker link.exe not found`. Это **BLOCKED**, не пройденный Windows-тест.

Дополнительный нативный Linux harness подключал неизменённый `dev_mode.rs` и выполнял реальные временные Git-репозитории, worktree, файлы и дочерние процессы; заменялись только Tauri-оболочка и Windows-специфичная обёртка Git. Результат — **12/12 PASS за 5.26 s**. Fixtures проверяют Builder-only origin, класс `frontend-core`, изоляцию Stable/data, staged/unstaged/untracked/ignored dirty guard, разделение DEV/Stable environment, атомарный health marker и запрет пути вне root, health ack с PID другого процесса, restart/rollback с сохранением last-good и возврат к Stable с сохранением DEV. При первом прогоне fixture обнаружил пропуск dirty-проверки старого worktree при появлении нового SHA; теперь текущий worktree проверяется на каждом poll до no-op или переключения. Harness не заменяет реальный Windows Cargo check и не является физической Windows-приёмкой. После scope review адресный Node-набор также прошёл **56/56** за 635.793589 ms: отдельный тест подтверждает, что `frontend-core` не запрашивается как CSS hot reload, а панель содержит границы Builder/Studio.

### Границы проверки текущего пакета

Studio orchestration и genuine JS/HTML hot reload без Core-компиляции — **вне этого Builder-пакета**, а не выполненные шаги. Физический Windows 10 restart, реальная release Core-компиляция нового EXE и его запуск, живой GitHub watch, WebView CSS, измерение ≤1 с на оборудовании владельца, тяжёлый CI и полная приёмка — **NOT_RUN**. Успешный `cargo check`, макет или Linux harness не подтверждают их и не превращают ограниченный пакет в complete Live DEV.

## Одна команда для просмотра

На Windows 10 нужны Git с поддержкой `git switch` и `git init -b`, Python 3.9+ и Node.js 22. Запускайте команды из доверенной копии ветки `develop` Builder. Держите сессии в собственном каталоге вне рабочих копий и установок. Папка конкретной сессии до первого запуска должна отсутствовать.

Чтобы увидеть макет Builder, выполните в PowerShell

```powershell
python -B tools/dev/live.py --session "$env:LOCALAPPDATA\drm-dev\builder"
```

Для Studio подготовьте отдельную [доверенную копию Studio и зависимости](https://github.com/dreamkinRU/drmLLMstudio/blob/develop/docs/DEV_LIVE.md). Параметр `--studio` указывает на корень этой копии. В примере она находится рядом с Builder.

```powershell
python -B tools/dev/live.py --studio ..\drmLLMstudio --session "$env:LOCALAPPDATA\drm-dev\studio"
```

Каждая команда открывает вкладку браузера и следит за `develop`. Для ветки агента добавьте `--branch feature/voice` и укажите отдельную папку сессии. С параметром `--no-browser` адрес выводится только в терминал. Ctrl+C останавливает получение изменений и локальный сервер. При ошибке Git инструмент завершает работу и оставляет файлы для диагностики.

## Раздельный запуск компонентов

Если нужно отделить синхронизацию исходников от обновления окна, используйте следующие команды вместо `live.py`.

```powershell
python -B tools/dev/live_source.py --project drmLLMstudio --session C:\drm-dev\studio --watch
python -B tools/dev/live_source.py --project drmBuildManager --session C:\drm-dev\builder --watch
```

Каждая команда занимает отдельное окно до Ctrl+C. Без `--watch` выполняется одно получение исходников. По умолчанию отслеживается `develop`. Для ветки агента запустите отдельную сессию в собственной папке.

```powershell
python tools/dev/live_source.py --project drmLLMstudio --branch feature/voice --session C:\drm-dev\voice --watch
```

После появления сообщения с SHA и путём в отдельном окне запустите один из визуальных режимов. Для Builder из доверенной копии Builder выполните

```powershell
node tools/dev/builder_ui.mjs --session C:\drm-dev\builder
```

Откройте показанный локальный адрес в браузере. Builder показывает статический макет HTML/CSS. JavaScript из рабочей копии Builder проверяется на синтаксис без выполнения, команды Tauri, сборка и управление проектами здесь недоступны. Для Studio команда запускается из доверенной копии Studio с подготовленными зависимостями и поддержкой `--session`.

```powershell
node apps/desktop/dev/live.mjs --session C:\drm-dev\studio
```

Доверяйте автообновление только знакомым веткам. В визуальном режиме Studio браузер исполняет JavaScript страницы. Не вводите в ней рабочие секреты. Скрипт получения исходников не запускает сборку, установку зависимостей или код из загруженной ветки.

## Правила сессии

- Скрипт получает по HTTPS только соответствующий публичный репозиторий `dreamkinRU`. Первый запрос загружает один коммит с деревом файлов. Последующие запросы принимают только потомков текущего SHA. Интервал между окончанием проверки и следующей проверкой равен 8 секундам.
- Папка `source` содержит выделенную копию с отсоединённым HEAD. Не помещайте туда `node_modules`, кэши, результаты сборки и пользовательские данные. Все локальные изменения, включая добавленные в индекс, неотслеживаемые и игнорируемые файлы, останавливают синхронизацию. Скрипт не сбрасывает изменения и не чистит рабочие копии.
- Проект, origin и ветка привязаны к папке сессии. Изменение Git-конфигурации, HEAD, подмена путей ссылками, подмодули, переписанная история и одновременное обновление приводят к остановке. Папку держите в личном каталоге с ограниченной записью. Локальный маркер предназначен для согласования процессов, он не подтверждает подлинность содержимого при постороннем доступе к каталогу.
- `ready.json` рядом с `source` атомарно заменяется при переходах `initializing → updating → ready`. Потребитель сверяет проект, ветку, состояние `ready` и одинаковый полный SHA перед чтением и после него. Готовность исходников не подтверждает прохождение тестов.
- Если нет связи или ветка отсутствует, исправьте причину и повторите команду. При сбое в процессе переключения останется `updating` или `update.lock`. Сохраните исходную папку для диагностики и создайте отдельную сессию. При смене ветки подключите визуальный режим к нужной сессии.

## Минимальная локальная проверка

```powershell
python -B tests/dev/test_live_source.py -v
python -B tests/dev/test_live.py -v
node --test tools/dev/builder_ui.test.mjs
node --test tests/packaging/test_dev_mode_ui.cjs tests/packaging/test_source_guard_ui.cjs tests/packaging/test_doctor_ui.cjs tests/packaging/test_one_click_update_ui.cjs
cargo test --release --locked --manifest-path portable-next/Cargo.toml dev_mode::tests -- --nocapture
```

Python-тесты работают на временных локальных Git-репозиториях без обращения к GitHub. Они проверяют выбор ветки, ограничение истории, повторное обновление, отказ при изменённой рабочей копии, ошибке переключения и подмене источника. Node-тесты проверяют одну команду DEV, переключение агента, CSS без сборки, блокировку Stable-действий и видимость ошибок. Rust-тесты `dev_mode::tests` проверяют allowlist, классификацию, кэш, восстановление, изоляцию данных, dirty guard, health marker, restart/rollback и возврат к Stable; их запуск на целевой Windows-среде требуется с MSVC linker и подготовленными зависимостями.
