# Восстановление DEV после публичного обновления

P0, PR #152. Не удалять portable-каталог, dev-sessions, cache, worktrees, data или журналы. Не запускать повторное публичное обновление для восстановления DEV.

## Диагностика без записи (Windows PowerShell 5.1)

Выполнить при запущенном Builder. Команды не останавливают процессы, не скачивают и не запускают EXE.

```powershell
Get-CimInstance Win32_Process -Filter "Name='drmbuildmanager.exe'" |
  ForEach-Object {
    $exe = $_.ExecutablePath
    if ($exe -and (Test-Path -LiteralPath $exe -PathType Leaf)) {
      [pscustomobject]@{
        PID = $_.ProcessId
        EXE = $exe
        SHA256 = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
        Version = (Get-Item -LiteralPath $exe).VersionInfo.FileVersion
      }
    }
  } | Format-List
```

Указать исходный каталог настроек Stable (по умолчанию каталог исходного portable EXE, либо ранее заданный DBM_CONFIG_DIR).

```powershell
$base = Read-Host 'Исходный каталог настроек Stable'
$root = Join-Path $base 'dev-sessions'
Get-ChildItem -LiteralPath $root -Directory -ErrorAction Stop |
  ForEach-Object {
    $marker = Join-Path $_.FullName 'session.json'
    if (Test-Path -LiteralPath $marker -PathType Leaf) {
      Get-Content -LiteralPath $marker -Raw | ConvertFrom-Json |
        Select-Object id,project,branch,root,stableExe,stableConfig,phase,lastGoodSha,runningSha,lastGoodKey,lastGoodNativeKey
    }
  } | Format-List
```

Если использовался DBM_DEV_ROOT, проверять именно этот каталог вместо dev-sessions. Отсутствие каталога по умолчанию не доказывает потерю сессии.

## Правила восстановления

- Не выбирать произвольную последнюю сессию автоматически: пользователь мог явно вернуться в Stable.
- В DEV-совместимом host повторный явный выбор того же проекта, ветки и исходной Stable identity использует существующий session.json через Session::create_at; новый каталог не требуется.
- Для запуска кэшированного EXE необходимы проверка receipt, SHA-256, native identity и исходной ревизии по контракту verify_core_candidate. Один совпавший хеш не заменяет весь контракт.
- Если публичный EXE не содержит DEV UI, сначала нужен проверенный DEV-совместимый host либо отдельный проверенный механизм восстановления. Не подменять EXE вручную и не устанавливать переменные DEV для произвольного бинарника.

Физическое восстановление и происхождение установленного EXE: NOT_RUN до получения локальных доказательств.

## Smart Fast и единый отчёт

Из корня чистой рабочей копии Builder сначала сформировать план без Cargo:

```powershell
python tools/release/rc_release.py smart-fast --base origin/develop --head HEAD
````

Только для осознанного запуска выбранных Rust-тестов добавить `--execute`. Используется существующий профиль live-dev и локальный target; очистка кэша не предусмотрена. Неизвестная область Rust требует полного набора тестов, поэтому сначала проверить native_commands. Instant CI не заменяет native PASS.

Диагностика конкретного EXE без запуска и без записи отчёта на диск:

```powershell
powershell.exe -NoProfile -File tools/qa/drm-acceptance.ps1 -SelfDiagnostics -BuilderExe 'C:\\path\\drmbuildmanager.exe'
```

UNKNOWN для канала означает отсутствие сравнения с доверенным манифестом или receipt. Диагностика не является физической приёмкой. Для физического preflight использовать существующий режим PhysicalPreflight того же сценария.
