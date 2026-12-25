# Модульный граф — первый этап

Studio main `8c4402c6`: Production собирает shared runtime с LLAMA_BUILD_SHARED_LIBS=1, а эксперимент Shader использует изолированный Cargo registry, patch и pack. Публикация модульного Preview переиспользует закреплённый артефакт, а не произвольные DLL. Поэтому нельзя считать независимую компиляцию Shader доказанной.

Добавлена экспериментальная схема frontend/runtime/shader/desktop с отдельным файлом receipts и SHA-256 каждого файла. Legacy профиль не изменён. Shader зависит от Runtime; Desktop зависит от всех трёх. Инвалидация входов консервативна. Пока не подключать схему к поставляемому профилю: требуется адаптер проверенного Runtime/Shader, проверка полного выходного пакета, бюджета 49901568 байт и запуска. Тест inventory не заменяет native acceptance. Stable unchanged.
