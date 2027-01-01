# Физическое доказательство RC

Документ описывает контракт `drm.physical-evidence.v2`; сам по себе он не является приёмкой и не открывает публикацию.

## Frozen aggregate review и trusted baseline

`source_sha` — полный SHA merge commit или squash commit PR в `develop`, а не HEAD feature-ветки. RC dispatch обязан выполняться на этом же SHA. `baseline_sha` — предыдущий accepted Stable; он сверяется с trusted release ID и bytes baseline manifest. Для `update.json` проверяется `sourceSha`, для checksum baseline — release `target_commitish`.

`verify-review` больше не ограничивается approval final PR head. Он повторно получает через GitHub API complete `baseline...source` compare, включая pagination, все commit SHA/авторов, baseline/source tree SHA, canonical files и `diff_sha256`. Независимый reviewer обязан проверить весь frozen delta, включая earlier parents и все включённые PR. Unreviewed earlier parent, пропущенная страница, подмена blob/коммита или расхождение tree блокируют RC.

Review доказательство находится в locked issue того же репозитория, в immutable comment schema `drm.rc-review.v1`. Оно связывает repository, `cycle_id`, baseline/source SHA и tree, `baseline_release_id`, `baseline_manifest_sha256`, complete `commit_shas`, `diff_sha256`, `result=APPROVED`, reviewer и `reviewed_at`. Comment body SHA-256, repository/URL, trusted association и `created_at == updated_at` обязательны.

`DRM_REVIEW_REVIEWER` и `DRM_PHYSICAL_ACCEPTOR` берутся только из protected repository `vars`, не из workflow inputs. Dispatch actor отличен от reviewer/acceptor; ни reviewer, ни acceptor не могут быть авторами любого commit полного delta. Rebase/squash, меняющий reviewed HEAD, conflict resolution и любое новое изменение требуют нового полного review.

## Доверенный источник физического доказательства

Физическое доказательство размещается как комментарий к locked issue или PR **того же репозитория**. В dispatch передаются номер issue/PR, immutable ID комментария и SHA-256 точных UTF-8 байтов `comment.body`. Произвольный JSON, локальный proof-файл и произвольная GitHub-ссылка не принимаются. Для comment обязательны `minimized != true` и `created_at == updated_at`.

Автор комментария должен совпасть с protected `DRM_PHYSICAL_ACCEPTOR`, иметь `author_association` `OWNER`, `MEMBER` или `COLLABORATOR` и не входить в авторов полного frozen delta. Самоприёмка запрещена. `publish` заново получает baseline release/manifest, integrated commit, complete compare, develop ref, review issue/comment и physical issue/comment через GitHub API; ошибка или отсутствие любого источника закрывает gate. Локальные `review-proof.json` и `physical-proof.json` являются только результатами этой проверки.

## Тело комментария

Тело комментария содержит только JSON без Markdown-обрамления. Пример для однофайлового payload; все значения должны быть заменены фактическими:

```json
{
  "schema": "drm.physical-evidence.v2",
  "project": "drmBuildManager",
  "cycle_id": "cycle-1",
  "source_sha": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
  "manifest_sha256": "2222222222222222222222222222222222222222222222222222222222222222",
  "result": "PASS",
  "windows10": true,
  "windows_architecture": "x64",
  "acceptor": "independent-reviewer",
  "tested_at": "2027-01-01T12:00:00Z",
  "artifacts": [
    {
      "path": "drmbuildmanager.exe",
      "sha256": "1111111111111111111111111111111111111111111111111111111111111111",
      "bytes": 1024
    }
  ]
}
```

`source_sha`, `cycle_id` и `manifest_sha256` обязаны совпасть с RC. `artifacts` обязан точно покрыть весь RC payload: путь, размер и SHA-256 каждого файла, без пропусков, лишних записей и дубликатов. Изменение комментария меняет его body SHA-256 и требует новой проверки; старый digest не подходит.

Для Builder обязательны физические Windows 10 x64 и `result=PASS`. Реальная публикация разрешена только отдельной командой владельца `Готовим релиз` после всех остальных gates.
