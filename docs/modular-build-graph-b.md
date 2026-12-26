# Modular Build Graph B (#45): локальный профиль с замороженным Runtime

Профиль `drmllmstudio-modular-local` закреплён на Studio `ebb1389c9bae9424e8907a6a2926a53ac4cc0766` (745). Импорт `drmllmstudio-modular-745` и Legacy не изменены.

## Контракты Studio
- Frontend: `npm ci --prefer-offline`, `npm run build`, `python scripts/make_icon.py` из Desktop Candidate workflow.
- Desktop: `cargo +1.100.1 build --release --locked` из `apps/desktop/src-tauri`; отдельный Cargo target и локальный build tag.
- Runtime и Shader: до штатного независимого контракта Studio используется только закреплённый набор из семи Runtime-файлов и Shader Pack, по размеру и SHA-256. Shader Freeze соблюдается, сборка шейдеров не запускается. Материализация принятых бинарных файлов **не является локальной компиляцией**.
- Экспериментальный исходный рецепт **уже существует** в Studio 745: [`.github/workflows/desktop-candidate.yml` (строки 603–663)](https://github.com/dreamkinRU/drmLLMstudio/blob/ebb1389c9bae9424e8907a6a2926a53ac4cc0766/.github/workflows/desktop-candidate.yml#L603-L663). Он включался только для `engineering/binary-anatomy-20261223`: изолированная копия Cargo registry, единственный `llama-cpp-sys-2-0.1.161`, `shader_pack.py patch`, подготовка `drm-shader-loader.h` и `DRM_SHADER_RAW_DIR`, Cargo `--features local-worker,vulkan` при `LLAMA_BUILD_SHARED_LIBS=1`, затем `shader_pack.py pack` и контроль размера. Это **эксперимент**, не совместимый стабильный интерфейс Builder.
- Shader Pack и патченный Vulkan Runtime связаны регистрацией шейдеров (имена, размеры, CRC и loader); независимая замена одного без доказанного контракта совместимости запрещена. Исторический Modular Preview [повторно использовал принятый артефакт](https://github.com/dreamkinRU/drmLLMstudio/blob/ebb1389c9bae9424e8907a6a2926a53ac4cc0766/.github/workflows/desktop-candidate.yml#L775-L781), а не пересобирал его.
- Граф активируется группами Frontend → Runtime → Shader → Desktop. Shader зависит от Runtime, Desktop от всех трёх. Отдельная квитанция и staging, сохранение Cargo/npm кэша. Изменённый выход восстанавливается из проверяемого кэша.
- Отличие исходников от закреплённой ревизии несовместимо с этим профилем; селективные ключи подготовлены для будущего контракта, но произвольная локальная компиляция Runtime/Shader **не реализована**.

## Приёмка на точном Builder HEAD `58343856a965373f995577b1ff39df8214949cd4`
- [Fast #51949161985](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51949161985) — **PASS**, включая PowerShell parser, SHA, selective frozen materialization/tamper recovery и проверки контрактов. Ранее Rust 62/62 PASS; повторные проверки не запускались.
- [Native #51949161987](https://github.com/dreamkinRU/drmBuildManager/actions/runs/51949161987) — **PASS**, реальный GUI cold/warm с запуском Desktop на закреплённом исходнике Studio. Cold 326838 мс; warm 2732 мс целиком, из них граф 57 мс. Четыре компонента: verified cache-hit; cold/warm EXE SHA совпадает.
- Это подтверждение **Windows CI**, не физическая приёмка владельца на Windows 10 + RX 7800 XT; физический запуск для данного PR — **NOT RUN**.
- Дополнительная независимая Runtime/Shader-компиляция — **NOT RUN / BLOCKED** до versioned hermetic Studio component contract: точные входы и toolchain, патчирование изолированного исходника, семифайловый Runtime, соответствующий Shader Pack, проверки хешей и зависимостей.

## Решение
Issue #45 остаётся **OPEN / PARTIAL** до полноценного независимого контракта. PR #46 остаётся **Draft**. Shader Freeze, Legacy и импорт 745 сохраняются. Main/Stable unchanged, CAS force=false, no independent workers, no merge/release.