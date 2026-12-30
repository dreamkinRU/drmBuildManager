# #96 — защищённый Stable preflight v0.1.38

Новый read-only preflight проверяет:
- exact owner/PR merge, main CAS, Stable release-branch CAS, версии и четыре assets обоих каналов;
- отдельные Fast PR 52743123585 / Main Fast 52752159496 / Protected Preview 52755673478, первый attempt, owner и точные обязательные job/step; ZIP provenance, размер и SHA-256;
- real Preview receipt и recovery bundle, точный инвентарь, changed только EXE (manifest обновляется штатно), rollback draft и E2E network/helper; Fast EXE и четыре скачанных assets каждого публичного канала;
- повторный provenance и CAS перед выдачей отчёта. Результат всегда publicationAllowed=false, никаких release writes или компиляции.

План release/stable-preflight-0138.json — отдельный неактивный снимок v0.1.38; не является publish request. Владелец подтвердил успешную физическую сборку и рабочую актуальную Studio со второй попытки. Первоначальный TLS timeout сохраняется в истории.

Локальные тесты: 23/23 (11 receipt, 12 live-preflight mock). Дополнительно прогнан на фактических GitHub API metadata и трёх уже сохранённых ZIP с проверенными digest. Public bytes в этом прогоне эмулируются содержимым проверенного recovery bundle, а не новым скачиванием из публичного канала: end-to-end live transport NOT RUN; приёмка этого гейта не заявлена.

Следующий этап: один read-only runner с токеном contents:read/actions:read и новым скачиванием обеих публичных цепочек. После применимого независимого ревью — отдельно защищённая версия publish transaction, durable backup, remote draft rollback probe и реальный Stable-to-Stable E2E, rollback только при ошибке. Не активировать legacy v0.1.29 request. Main, release/stable-promotion, Stable и Preview не изменены; CAS force=false, no rebuild, no independent workers.
