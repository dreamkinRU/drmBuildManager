# Архитектура текущего Portable-кандидата

Rust + Tauri 2. UI вызывает команды движка. .NET CLI в src/drmbuildmanager
и NSIS harness — история; новый CLI не является обязательным MVP.

## Source and artifacts

Git manager проверяет origin, закреплённый SHA или sourceRef. Dirty checkout
сохраняется, обновление выполняется в отдельном worktree. Tracked edits не
игнорируются; известные generated outputs исключены из dirty-проверки. Сборка
повторно проверяет HEAD и профиль после выполнения. Перед запуском проверяется
последний успешный run manifest для workspace/profile с SHA всех outputs.
Непроверенные старые результаты сохраняются в backup вместо ложного PASS.

## Local graph

Studio adapter задаёт три последовательных группы: frontend (npm ci/build,
icon), worker (cargo fetch/build Vulkan, sidecar), desktop (metadata/fetch,
Production test, build). build_graph.rs хранит receipts с SHA Git blobs,
команд, эффективного toolchain, dependencies и проверенными SHA результатов.
Frontend-only входы не входят в worker key; неопределённые пути включаются
консервативно. Fast может пропустить только подтверждённую группу; Production
не пропускает команды. CACHED и SKIPPED — не выполненные тесты. Старое
Cargo/CMake target cache не удаляется. Смена профиля/SDK создаёт новый CI key.

## Tools and execution

Перед известными production-профилями проверяются версии Rust/Cargo и Node,
путь MSVC, наличие Vulkan SDK, версия headers и SHA shader compiler/libclang.
При необходимости готовятся Rust, Node, CMake/Ninja и libclang рядом с EXE.
MSVC/Windows SDK, Python, Git, Vulkan SDK и WebView2 с чистой Windows могут
потребовать ручной подготовки; не обещается полная автономная установка.
Windows Job Object сохраняет существующую отмену дерева процессов.

## Update

Stable latest не изменяется в этой работе; Preview выбирается пользователем.
Согласование полного manifest digest, запрет downgrade, скачивание только
не совпадающих файлов, проверка helper SHA, restart acknowledgement и rollback.
Нет независимой цифровой подписи. Запуск и проверка физического GPU — разные gates.
