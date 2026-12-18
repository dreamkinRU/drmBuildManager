# drmBuildManager CLI — начальный фрагмент

Цель: .NET 10. Команды этого фрагмента: `doctor --json`, `projects --json` и `plan --project ID --ref <40-hex-sha> --mode portable|installer --json`.

Эта версия только читает данные. Она не устанавливает инструменты, не получает Git refs, не выполняет checkout источника, не запускает шаги профиля, не собирает, не пакует, не устанавливает и не запускает приложения.

## Использование

```powershell
dotnet run --project src/drmbuildmanager -- doctor --json
dotnet run --project src/drmbuildmanager -- projects --json
dotnet run --project src/drmbuildmanager -- plan --project drmllmstudio --ref 54a8246e9f14c7b99a2fcf0c8b59dcca8b240ec1 --mode installer --json
```

Корень репозитория обнаруживается подъёмом от текущего каталога, пока не будет найден каталог `profiles/`. Используйте `--root <path>`, чтобы указать его явно.

Коды выхода: `0` — операция завершена; `2` — неправильный ввод; `3` — отсутствуют предварительные требования или профиль устарел/не поддерживается; `4` — ошибка операции; `5` — отменено; `6` — внутренняя ошибка. `doctor` сообщает результаты проверок, но не устанавливает и не ремонтирует инструменты. Вывод stdout/stderr проверки ограничен и не возвращается полностью.
