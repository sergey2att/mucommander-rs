# mucommander-rs

Rust-порт файлового менеджера [muCommander](https://github.com/mucommander/mucommander)
(GPL-3.0). Цель — быстрый и лёгкий файловый менеджер с паритетом по функциям.

**Статус:** этап 2.3 (`mc-prefs`: пользовательские настройки, бэкапы, каталог настроек, миграция) завершён; следующий — 3.1 (`mc-io`: потоки и счётчики).

- Правила и обязательные требования: [`AGENTS.md`](AGENTS.md)
- Архитектура, маппинг Java → Rust, бюджеты: [`docs/REFERENCE.md`](docs/REFERENCE.md)
- Этапы, статусы, бэклог: [`docs/STAGES.md`](docs/STAGES.md)

Источник для порта: `mucommander/mucommander` @ `cb3d4dfb083a5f681e3e3d93f9680c7db78f4ddc`
(216 969 строк `src/main` на Java, из них 74 023 — Swing-GUI).
