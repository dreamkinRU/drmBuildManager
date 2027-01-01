# Физическое доказательство RC

Документ описывает контракт `drm.physical-evidence.v2`; сам по себе он не является приёмкой и не открывает публикацию.

## Интегрированная ревизия и ревью

`source_sha` — полный SHA merge commit или squash commit PR в `develop`, а не HEAD feature-ветки. RC dispatch обязан выполняться на этом же SHA. `verify-review` проверяет:

- `pull.merge_commit_sha == source_sha` и наличие source в текущем `develop`;
- ordinary merge по второму родителю `head.sha` либо squash по новому коммиту с одним родителем;
- точное совпадение состава файлов и blob SHA интегрированного diff с diff ревьювенного PR head;
- `APPROVED` ожидаемого независимого reviewer на exact PR head и доверенную `author_association`;
- отсутствие reviewer среди авторов PR и всех его коммитов.

Rebase/fast-forward, устаревший review SHA, неревьювенный conflict resolution и расхождение diff блокируют RC.

## Доверенный источник

Доказательство размещается как комментарий к issue или PR **того же репозитория**. В dispatch передаются номер issue/PR, неизменяемый ID комментария, SHA-256 точных UTF-8 байтов `comment.body` и ожидаемый логин acceptor. Произвольный JSON, локальный proof-файл и произвольная GitHub-ссылка не принимаются.

Автор комментария должен совпасть с ожидаемым acceptor, иметь `author_association` `OWNER`, `MEMBER` или `COLLABORATOR` и не входить в авторов PR и его коммитов. Самоприёмка запрещена. `publish` заново получает PR, reviews, commits, compare, develop ref, issue и comment через GitHub API; ошибка или отсутствие любого источника закрывает gate. Локальные `review-proof.json` и `physical-proof.json` являются только результатами этой проверки.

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
