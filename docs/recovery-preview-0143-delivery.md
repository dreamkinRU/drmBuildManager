# Одноразовая защищённая доставка Preview v0.1.43 — подготовка без публикации

## Зафиксированная область

Source `81db104f183dc048655e0711960a9629e73acbfb`, Builder tree `8524e1c565a9227e64bcfe411db3b3d06744af6d`, merged #153. Замороженный preflight [#154](https://github.com/dreamkinRU/drmBuildManager/pull/154) HEAD `439eb820d15fc0e082b7401fa676a88dc55cdc67`, PASS [53305646355](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53305646355). Immutable evidence #18468631859 SHA-256 `927a3b0762b9e4c79d34d10ce03176da3c17c12cb187fa6c0cfe0058a9fb82ed`; EXE SHA-256 `3f4ece3a89c2dbfe71822de7cf3faa2518c3bed07501cf211011594f9faa5d0a`. Обычный Protected Preview, RC/Stable, main, develop, продукт, профили и кэши не меняются. Владелец squash-merge #155: Develop `e9b1c7843de696c2aa4a626c3b4ea6b17393105f`, tree `e357ef99723e7fe3cdce9b7fc3e89bbd7b7b7f96` идентичен старому gate `4d9670d8507f80e20d7d298077a95626c1613665`. Новый Draft PR — один прямой потомок этого Develop, ровно четыре изменённых delivery-only файла. Source EXE не меняется. Старый plan недействителен; проверяем provenance #153/#155 и отсутствие любой попытки publication старого gate.

## План: только чтение

Открытие Draft PR в develop из `feature/recovery-preview-0143-rebind` запускает один адресный офлайн-набор и read-only проверку exact SHA/refs, merged #153, обязательных CI шагов Fast/Production и предыдущего Protected Preview, receipt и всех байтов immutable evidence. Повторно скачиваются текущие публичные Preview/Stable; проверяются метаданные и CAS по каждому asset, не только update.json. Receipt `recovery-preview-0143-transaction-plan` содержит exact gate SHA, исходную ревизию, ID/digest резервного архива и полные отпечатки каналов; `publishAuthorized=false`. В этом job токен только read, сам код не принимает команды записи. Обычный Protected Preview и два предшествующих CI не перезапускаются.

## Последующая активация — НЕ выполнять при подготовке

Только после отдельного явного разрешения владельца на конкретный HEAD, ID и digest проверенного plan artifact, версия 0.1.43 и исходный evidence:

- Прочитать и независимо проверить финальный plan artifact. Никаких изменений gate HEAD после утверждения. Отдельно вывести PR из Draft; сам ready-for-review не запускает публикацию.
- Записать в описание PR одну явную строку в формате `DBM-APPROVAL: PUBLISH preview-0.1.43 <exact-gate-sha> <plan-artifact-id>:<plan-zip-sha256>`. Добавление строки само по себе не запускает публикацию.
- Только затем владелец одним событием `labeled` добавляет точную метку `publish-recovery-preview-0143`. Не создавать метку/не добавлять её до отдельного разрешения. Workflow PR same-repo проверяет owner actor и triggering_actor, первую попытку, live PR approval, точные refs, accepted source и только четыре разрешённых изменения поверх закреплённого Develop. Только этот job получает contents:write. Не использовать pull_request_target.

## Транзакция

1. Сверить exact provenance старых CI, preflight evidence и plan artifact, включая успешные обязательные шаги; перепроверить SHA-256 архивов, byte-for-byte EXE, состав manifest. Перед стартом убедиться, что для exact HEAD не было другой попытки publish и в истории присутствует текущий run. Повтор/rerun запрещён.
2. Обязателен durable backup старых байтов из строго закреплённого evidence #18468631859, который скачан и проверен в plan и заново в write job. Сверить фактические Preview/Stable и прежние metadata/ID/digests, сохранить fresh snapshots.
3. Только после активации выполнить реальную remote private-draft rollback rehearsal исходным проверенным Gate (old → candidate → old, readback). При сбое публичный канал не трогать; возможный незавершённый private draft оставить для диагностики, не удалять чужие ресурсы.
4. Ещё раз сверить approval, refs, CI и CAS. Тот же concurrency group `drm-protected-preview` сериализует запуск со штатным gate. Запрещены параллельные ручные release writes. GitHub Releases не предоставляет атомарную транзакцию на весь набор assets: fresh CAS, серверный pending marker и serial workflow минимизируют, но не исключают гонку с внешним администратором.
5. Поставить собственный pending marker, изменить только Preview. Дополнительный транспортный allowlist допускает запись только точных metadata и известных asset ID собственного Preview/probe; чужие assets и Stable запретить. Неизменные профили не переupload; новый EXE первым, update.json последним. Затем прочитать опубликованные байты и выполнить существующий Windows helper + stable-discovery E2E без Cargo и без компиляции Studio/Builder. После проверок сверить финальные Preview, Stable, refs и ownership. Физическая Windows 10/RX 7800 XT приёмка владельца отдельно.
6. При ошибке транзакции rollback по старым байтам только при собственном marker и допустимых digest; при исчезновении marker, сторонних byte/metadata или изменении Stable — отказ и диагностика. При потере runner отдельный owner recovery только с `DBM-APPROVAL: RECOVER preview-0.1.43 <exact-gate-sha> <plan-artifact-id>:<plan-zip-sha256> <failed-publish-run-id>` и меткой `recover-recovery-preview-0143`, первой попыткой, точным неуспешным write step (не ошибкой upload доказательств после успешной публикации). Recovery не начинает публикацию и не имеет права менять Stable. При неоднозначном состоянии не выполнять ручной повтор.

Исключительный Preview сохраняет pending marker стандартного формата, чтобы штатный gate после прерванной записи отказал. История delivery run относится к новой изолированной workflow, а не к обычному main Protected Preview; прежний исторический plan не принимает её как штатный выпуск из main. После recovery действуют DEV → RC → Stable. **Не merge новый Draft PR до завершения доставки:** любое изменение Develop снова ломает закреплённый CAS.

## Этап подготовки

В рамках этого PR запускаются исключительно офлайн-тесты и read-only plan. Publish/recover jobs должны быть SKIPPED. Реальная private draft rehearsal, запись и rollback в GitHub Releases, E2E на Windows и физическая приёмка **NOT_RUN**. Локальный тест fake API моделирует транзакцию, но не доказывает реальную доставку. Проверенный ранее EXE не заменяется и не пересобирается.
