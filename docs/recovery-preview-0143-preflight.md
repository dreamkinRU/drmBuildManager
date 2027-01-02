# P0: одноразовая read-only проверка восстановления DEV через Preview 0.1.43

## Граница

Владелец утвердил интеграцию [#153](https://github.com/dreamkinRU/drmBuildManager/pull/153) в develop. В рамках исключения из DEV → RC → Stable готовим только доказательства доставки **0.1.43**. Не меняем обычный Protected Preview, RC/Stable, main, develop, продуктовые исходники, профили, компиляторы и кэши. Не используем это как новый путь публикации.

Проверенный исходный SHA: `81db104f183dc048655e0711960a9629e73acbfb`, точный Builder tree `8524e1c565a9227e64bcfe411db3b3d06744af6d`. Пакет жёстко привязан к этой ревизии и версиям Preview 0.1.42 / Stable 0.1.38. Полный контракт, в том числе ID артефактов, SHA-256 ZIP/EXE/manifest и снимок текущих release metadata/asset identities, находится в `tools/release/recovery_preview_0143_contract.json`.

## Выполнение проверки

Один автоматический read-only job при открытии Draft PR из `feature/recovery-preview-0143-preflight` в develop владельцем. Workflow использует только права чтения содержимого, Actions, PR. Checkout закрепляется на head PR, без сохранения credentials. Не используется `pull_request_target`. Только первая попытка, только указанная ветка, один непосредственный потомок принятого source с ровно пятью добавленными delivery-only файлами. Любое движение main, develop или gate ref во время проверки вызывает отказ.

1. Адресные офлайн-тесты: `python tests/packaging/test_recovery_preview_0143.py`.
2. Верификация текущего GitHub PR #153 как реально merged с exact source SHA. Проверка точного HEAD Draft PR, SHA дерева Builder и четырёх источников входов через сохранённый Builder tree.
3. Fast [53294963367](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53294963367), Production [53297497261](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53297497261): exact source, workflow, owner, первая попытка, обязательные шаги success, старые publish jobs skipped. Предыдущий Protected Preview [53132841528](https://github.com/dreamkinRU/drmBuildManager/actions/runs/53132841528) также проверяется.
4. Загрузить ZIP Fast #18465090965 и Production #18466295893 по точным ID, проверить срок действия, SHA-256 архива, безопасный список файлов, SHA-256 и побайтное равенство EXE, version/source, размеры, хеши и пути всех файлов manifest.
5. Сверить ID, metadata и хеш каждого публичного asset с фиксированным контрактом. Скачать фактические bytes Preview и Stable; проверить оба manifest. Повторно проверить refs, CI, artifact metadata и release fingerprints после загрузок. Если CAS изменился, ничего не перезаписывать.
6. Только после всех успешных проверок сохранить отдельный artifact `recovery-preview-0143-read-only-evidence`: `receipt.json`, `candidate/`, `fast/`, `preview/`, `stable/`. Это read-only снимок на момент проверки, **не** готовый bundle старого Protected Preview: другая схема и отсутствует разрешение publish.

Прямого ручного workflow_dispatch здесь нет: чтобы не менять main, используется pull_request с проверкой владельца и ограниченной ветки. Ручной rerun той же транзакции запрещён; при ошибке сначала диагностика и новая явная проверка изменённого контракта, а не произвольное ослабление guards.

## Остановка и последующая доставка

В коде этого checker нет команды публикации/восстановления, изменения release assets, транспорт с двумя независимыми GET-only ограничителями. Никакого Cargo, Windows GUI или запуска EXE; локальный staging временный, нет кеширующих actions. Старый скрипт `tools/release/protected_preview.py` и его workflow не меняются; используются только уже проверенные функции GET, безопасного ZIP и snapshot, без обращения к методам публикации.

Даже PASS нового preflight не отменяет требование старого gate к main и Main Fast. Изменение контракта Protected Preview либо реализация ограниченной отдельной транзакции доставки требует нового утверждения владельцем. Перед любой будущей записью необходимы fresh proof, точное согласование gate-code SHA, исключение конкурентной публикации, новый CAS всех refs/assets, durable backup с readback, rollback только собственной транзакции и проверка доставки. Самоприёмка и утверждение физической Windows 10/RX 7800 XT отсутствуют. Все последующие выпуски идут по обычному DEV → RC → Stable.
