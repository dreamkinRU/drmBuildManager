# Кандидат drmBuildManager для Windows

Этот пакет содержит автономный .NET 10 CLI для Windows x64 и одобренный профиль сборки drmLLMstudio; GGUF-моделей в нём нет. Второго GUI у CLI нет.

Запустите `DrmBuildManager.exe --smoke-test`, чтобы проверить установленный профиль. Это НЕ запускает генерацию модели, не компилирует drmLLMstudio и не доказывает приёмку продукта на Windows 10.

Из PowerShell внутри распакованного или установленного каталога:

```powershell
.\DrmBuildManager.exe doctor --json
.\DrmBuildManager.exe projects --json
.\DrmBuildManager.exe plan --project drmllmstudio --ref 54a8246e9f14c7b99a2fcf0c8b59dcca8b240ec1 --mode installer --json
```

Локальная сборка требует выделенный чистый клон Git `https://github.com/dreamkinRU/drmLLMstudio.git`, Git, MSVC x64/Windows SDK, Rust 1.100.1, Node, Python, CMake, libclang, NSIS и другие зависимости, сверенные с выбранным исходником Studio. Профиль сборки закрепляет более старую ревизию Studio и не гарантирует Vulkan или полностью рабочий продукт.

Команда `update` требует `--workspace <dedicated-clone>` и закреплённый SHA. `build` также требует выделенную рабочую копию, точный SHA и `--mode installer`. Текущая интеграция компилятора — кандидат; перед доверием результатам изучите журналы и проверьте фактические пути набора инструментов. Скачивание моделей не выполняется.

Используйте одноразовую Windows VM для тестов установки NSIS. Этот кандидат релиза НЕ ПРИНЯТ для Windows 10, пока нет доказательств локальной приёмки.
