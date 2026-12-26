# Modular Build Graph B (#45): локальный профиль с замороженным Runtime

Профиль `drmllmstudio-modular-local` закреплён на Studio `ebb1389c9bae9424e8907a6a2926a53ac4cc0766` (745). Импорт `drmllmstudio-modular-745` и Legacy не изменены.

## Контракты Studio
- Frontend: `npm ci --prefer-offline`, `npm run build`, `python scripts/make_icon.py` из Desktop Candidate workflow.
- Desktop: `cargo +1.100.1 build --release --locked` из `apps/desktop/src-tauri`; отдельный Cargo target и локальный build tag.
- Runtime и Shader: 745 был собран с отдельным loader, трансформацией Cargo registry и генерацией pack. Обычная shared-сборка не равноценна этому Runtime. До штатного независимого контракта Studio используется только закреплённый набор из семи Runtime-файлов и Shader Pack, по размеру и SHA-256. Shader Freeze соблюдается, сборка шейдеров не запускается.
- Граф активируется группами Frontend → Runtime → Shader → Desktop. Shader зависит от Runtime, Desktop от всех трёх. Отдельная квитанция и staging, сохранение Cargo/npm кэша. Изменённый выход восстанавливается из проверяемого кэша.
- Отличие исходников от закреплённой ревизии несовместимо с этим профилем; селективные ключи подготовлены для будущего контракта, но произвольная локальная компиляция Runtime/Shader НЕ РЕАЛИЗОВАНА.

## Приёмка
Проверка SHA и независимых загрузок, инвалидация ключей, реальная сборка Desktop через GUI, повторный запуск с кэшем. Windows и физическая приёмка владельца отдельно; до получения фактических результатов NOT RUN. Issue #45 остаётся открытой до полного независимого контракта.
