# Физический отказ обновления v0.1.19

Windows PowerShell 5.1: Move-Item -Force / FileInfo.MoveTo — файл уже существует. Journal phase=apply, owner 42024, helper 26472, recovery 36308; старый PID 14916. SHA-256 установленного EXE и .restore совпадает с журналом: DC9A7FCA07DDA5C81D7F0141E107F70E34E67DD7311A1CA1005F1ADA08329989. Новый EXE: 4F5F6B83526ED6D155F3F89486AFEA1EDC39A21DDFA1DF987B5765195C6D6516.

Исправление-кандидат: File.Replace, пропуск идентичного rollback, проверка других экземпляров, внешний recovery из доверенного checkout. Не проверено на Windows; выпуск заблокирован до целевой регрессии. Stable unchanged.
