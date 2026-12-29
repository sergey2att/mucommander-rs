# REFERENCE — mucommander-rs

Справочник по проекту: что портируем, как устроен целевой код, какие бюджеты и правила.
Требования R1–R4 и процесс — в `../AGENTS.md`. Нарезка работ — в `STAGES.md`.

Все числа ниже получены на клоне оригинала:

```
git clone --depth 1 https://github.com/mucommander/mucommander /tmp/mucommander-probe
# HEAD: cb3d4dfb083a5f681e3e3d93f9680c7db78f4ddc (2026-12-27)
find . -name '*.java' | wc -l                                   # 1448
find . -name '*.java' -exec cat {} + | wc -l                    # 229 928 (main + test)
find . -path '*/src/main/*' -name '*.java' -exec cat {} + | wc -l   # 216 969
find . -path '*/src/test/*' -name '*.java' -exec cat {} + | wc -l   # 12 958 (72 файла)
```

## 1. Объём оригинала

| Группа | Java-модули | Строк `src/main` |
|---|---|---:|
| GUI (Swing) | `mucommander-core/…/ui` | 74 023 |
| Swing-хелперы | `commons-util/…/util/ui` | 3 190 |
| Ядро без UI | `mucommander-core` (job, search, bookmark, snapshot, auth, extension, core, text, module, utils) | 18 015 |
| Фундамент (без Swing-части) | `commons-util` (без `ui/`), `commons-collections`, `commons-runtime`, `commons-conf`, `commons-io` | 13 648 |
| VFS | `commons-file`, `protocol-api`, `viewer-api`, `os-api` | 23 808 |
| Сервисы | `command`, `process`, `preferences`, `translator`, `encoding`, `core-preload`, `archiver`, `bonjour` | 8 118 |
| Форматы | `format-*` (13 модулей), `apache-bzip2`, `sevenzipjbindings` | 15 104 |
| Протоколы | `protocol-*` (15 модулей), `sun-net-www` | 44 957 |
| Просмотрщики | `viewer-text`, `viewer-binary`, `viewer-image`, `viewer-pdf` | 8 242 |
| Интеграция с ОС | `os-macos`, `os-macos-java8`, `os-linux`, `os-win`, `os-openvms` | 6 947 |
| Точка входа | `src/main` (launcher, Configuration, JSystemThemeDetector) | 891 |
| Обёртка | `jetbrains-jediterm` | 26 |
| **Итого** | | **216 969** |

Крупные отдельные модули (строк `src/main`):
`core` 92 038, `protocol-nfs` 22 762 (там же вендоренный `com.sun.xfilechooser`), `commons-file` 21 052,
`format-zip` 6 380, `commons-io` 6 319, `commons-util` 5 614 (из них 3 190 — Swing-хелперы `util/ui/*`),
`viewer-binary` 4 431, `apache-bzip2` 3 975, `commons-conf` 3 772, `os-linux` 2 421, `os-macos` 2 382,
`command` 2 360, `viewer-text` 2 230, `protocol-smb` 2 191, `os-api` 2 039, `protocol-vsphere` 1 956,
`protocol-ftp` 1 908, `protocol-gcs` 1 835, `protocol-s3` 1 827, `preferences` 1 704.

Внешние зависимости (`*.gradle`): **61 артефакт** — aws/azure/google SDK, `smbj`, `jcifs-ng`, `jsch`,
`dropbox-core-sdk`, `ovirt-sdk`, `junrar`, `zip4j`, `jediterm`, `pty4j`, `sevenzipjbinding`, `flatlaf`,
`vaqua`, `jna`, `icu4j`, `jmdns`, `snakeyaml`, `commons-compress`, `lz4`… Список целей для замены — §4.

Swing/AWT используется в **318 файлах** (`javax.swing` в импортах).

## 2. Лицензия

Оригинал — GPL-3.0 (`LICENSE:38-39` в клоне). Порт — производная работа → **проект под GPL-3.0**.
`cargo-deny` настраивается на `allow = ["GPL-3.0-only", "MIT", "Apache-2.0", "BSD-2-Clause",
"BSD-3-Clause", "ISC", "Unicode-3.0", "Zlib", "MPL-2.0", "CC0-1.0", "BSL-1.0"]`; всё остальное —
запрос на исключение. Крейты с LGPL/GPL-2.0-only — только после отдельного решения.

## 3. Целевая архитектура (workspace)

```
mucommander-rs/
├── Cargo.toml                # workspace, общие lints и профили
├── rust-toolchain.toml
├── deny.toml
├── crates/
│   ├── mc-util/              # commons-util (без Swing) + commons-collections
│   ├── mc-runtime/           # commons-runtime: ОС, архитектура, окружение
│   ├── mc-conf/              # commons-conf: конфигурация, источники, слушатели
│   ├── mc-prefs/             # mucommander-preferences: пользовательские настройки
│   ├── mc-io/                # commons-io: bounded-потоки, счётчики, base64, BOM, checksum
│   ├── mc-vfs/               # commons-file: File-хендл, FileFactory, атрибуты, права, URL, пути
│   ├── mc-vfs-local/         # protocol/local: локальная ФС
│   ├── mc-vfs-api/           # protocol-api + viewer-api + os-api (трейты)
│   ├── mc-filter/            # commons-file/filter (37 классов → один набор предикатов)
│   ├── mc-archive/           # archiver: абстракция архива
│   ├── mc-format/            # форматы архивов, feature на формат (zip, tar, gz, bz2, xz, 7z, rar, iso, ar, cpio, rpm, lst)
│   ├── mc-proto-*/           # по крейту на протокол (ftp, sftp, http, s3, …)
│   ├── mc-viewer-*/          # text, binary, image, pdf
│   ├── mc-os-*/              # macos, unix, windows
│   ├── mc-job/               # core/job: менеджер заданий, прогресс, отмена
│   ├── mc-search/            # core/search
│   ├── mc-bookmark/          # core/bookmark
│   ├── mc-auth/              # core/auth
│   ├── mc-snapshot/          # core/snapshot
│   ├── mc-text/              # core/text
│   ├── mc-command/           # command
│   ├── mc-process/           # process
│   ├── mc-translator/        # translator (30 словарей)
│   ├── mc-encoding/          # encoding
│   ├── mc-gui/               # приложение и GUI
│   ├── mc-cli/               # headless CLI (тесты, бенчмарки, скрипты)
│   └── mc-testkit/           # тестовые хелперы, мок-серверы, генератор фикстур
├── docs/
│   ├── REFERENCE.md
│   ├── STAGES.md             # индекс этапов и статусы
│   ├── phases/               # по файлу на фазу (этапы, чек-лист, DoD, журнал)
│   ├── JOURNAL.md            # журнал калибровки оценок
│   ├── BACKLOG.md            # бэклог
│   ├── perf/BUDGETS.md       # этап 0.2
│   ├── waivers.md            # исключения покрытия
│   └── fixtures/             # эталонные данные из Java-оригинала
├── scripts/                  # bench-java.sh, perf-gate.sh, coverage.sh
└── benches/                  # criterion
```

Правила структуры:

- Зависимости идут только «вниз»: `mc-gui → protocols/viewers → mc-vfs → mc-io/mc-util`.
  Циклов нет — это проверяется графом зависимостей (`cargo tree`).
- Крейт = одна зона ответственности; «комбайн» не создаётся. Размер 1–6 тыс. строк — норма.
- `mc-vfs` не знает про конкретные протоколы: они регистрируются как `FileSystemProvider`
  через явный список в `mc-gui` (без рефлексии и глобальных статических регистраций).
- Платформенный код — только в `mc-os-*` и `mc-sys-*`; остальные крейты платформонезависимы.

## 4. Маппинг Java → Rust

| Java | Rust | Комментарий |
|---|---|---|
| `commons-util` (без `ui/*`) | `mc-util` | `StringUtils`, `CollectionUtils`, `Pair`, `CircularByteBuffer`, `LocaleUtils`, xml-хелперы |
| `commons-util/ui/*` (3 190 строк) | **не портируется** | Swing-хелперы (layout, dialog, button, spinner, border) |
| `commons-collections` | `mc-util::collections` | 378 строк, тривиально |
| `commons-runtime` | `mc-runtime` | ОС/архитектура — `std::env::consts`, версии ОС — платформенные вызовы |
| `commons-conf` | `mc-conf` | XML-конфиг, источники, слушатели; в Rust — типизированная схема без рефлексии |
| `mucommander-preferences` | `mc-prefs` | пользовательские настройки, бэкапы |
| `commons-io` | `mc-io` | bounded-потоки, счётчики, `BufferPool`, base64, BOM, `EncodingDetector`, checksum |
| `commons-file` (`AbstractFile`, `FileFactory`, `FileURL`, `FileAttributes`, `FilePermissions`, `MimeTypes`, `PathCanonizer`, `SchemeHandler`…) | `mc-vfs` | ключевой трейт `File` + `FileSystem`/`SchemeHandler`; семантика URL сохраняется |
| `commons-file/protocol/local` | `mc-vfs-local` | `std::fs` + быстрые пути (`copy_file_range`/`clonefile`) |
| `commons-file/filter` (37 классов) | `mc-filter` | предикаты + комбинаторы (`And`, `Or`, `Not`), proptest |
| `protocol-api`, `viewer-api`, `os-api` | `mc-vfs-api` | трейты провайдеров |
| `mucommander-archiver` | `mc-archive` | абстракция архива/записи |
| `format-*`, `apache-bzip2`, `sevenzipjbindings` | `mc-format` + крейты | zip → `zip`, tar → `tar`, gz → `flate2`, bz2 → `bzip2`, xz → `xz2`, 7z → `sevenz-rust`, rar → `unrar`; свой код только для `iso`, `ar`, `cpio`, `rpm`, `lst` (≈1,8 тыс. строк Java) |
| `protocol-ftp` | `mc-proto-ftp` | `suppaftp` или свой клиент; сравнить по скорости |
| `protocol-sftp` | `mc-proto-sftp` | `russh` / `ssh2` |
| `protocol-http` | `mc-proto-http` | `reqwest` (rustls, без OpenSSL) или `ureq` |
| `protocol-s3` | `mc-proto-s3` | `aws-sdk-s3` — тяжёлый; рассмотреть `rust-s3`; замер обязателен |
| `protocol-smb` (+ `smbj`) | `mc-proto-smb` | `smb`-крейты сырые; оценить объём до этапа 7 |
| `protocol-nfs` + `sun-net-www` (24,3 тыс. строк) | `mc-proto-nfs` | вендоренный клиент ONC RPC/NFS; свой минимальный NFSv3 или дроп (см. открытые вопросы) |
| `protocol-gcs`, `dropbox`, `onedrive`, `gdrive`, `ovirt`, `vsphere`, `hadoop`, `adb`, `registry`, `bonjour` | `mc-proto-*` | дальний приоритет; `bonjour` → `mdns-sd` |
| `viewer-text`, `viewer-binary`, `viewer-image`, `viewer-pdf` | `mc-viewer-*` | pdf — решение по движку (pdfium/`pdf`-рендер) до этапа 9 |
| `os-macos` (+ `os-macos-java8`), `os-linux`, `os-win` | `mc-os-*` | JNA/vaqua/Aqua → свои вызовы; macOS — NSWorkspace/Trash через `objc2`-семейство |
| `command` | `mc-command` | реестр команд, исполнитель |
| `process` | `mc-process` | запуск внешних процессов, лимиты, отмена |
| `translator` + 30 `dictionary_*.properties` | `mc-translator` | существующие словари читаем как есть |
| `encoding` | `mc-encoding` | кодировки/декодирование имён |
| `core/job`, `core/search`, `core/bookmark`, `core/auth`, `core/snapshot`, `core/text`, `core/utils` | `mc-job`, `mc-search`, `mc-bookmark`, `mc-auth`, `mc-snapshot`, `mc-text` | порт логики, без Swing-зависимостей |
| `jetbrains-jediterm` (26 строк-обёртка) | **не портируется** | внешняя библиотека; терминал — отдельное решение |
| `extension` (`ExtensionManager`, загрузка классов) | **не портируется в v1** | плагины на JVM-классах в Rust не переносятся |
| `src/main` (`muCommander`, `Configuration`, `UserPreferencesDir`, `JSystemThemeDetector`) | `mc-gui`, `mc-cli` | сборка приложения, выбор темы ОС |

## 5. Что не портируется

- Swing/AWT-код (74 023 строки `core/ui` + 3 190 строк `commons-util/ui`) — заменяется новым GUI.
- `jetbrains-jediterm` и `pty4j`-терминал — вне v1.
- `extension` (динамическая загрузка JVM-плагинов).
- `os-openvms` (85 строк) — ровно как в оригинале, отдельной платформой не занимаемся.
- Третьи библиотеки, попавшие в дерево (`apache-bzip2`, `sevenzipjbindings`, `sun-net-www`,
  `gson`, `kotlin-reflect`) — заменяются крейтами, их код не переносится.

Итого «настоящего» кода для порта: 216 969 − 74 023 − 3 190 − ~10 000 (третьи библиотеки и обёртки)
≈ **130 тыс. строк Java** плюс полностью новый GUI.

## 6. R1 — скорость: методика и бюджеты

Бюджеты (целевые; финальные значения — в `docs/perf/BUDGETS.md` после этапа 0.2, там же
замеры Java-оригинала на этой машине):

| Метрика | Как мерить |
|---|---|
| Холодный старт до первого кадра | `hyperfine --warmup 1` (или замер внутри `mc-gui` по метке времени), 5+ прогонов, медиана |
| RSS в покое | `/usr/bin/time -l` (macOS: `maximum resident set size`), либо `proc_pid_rusage`; для GUI — `ps -o rss=` через 5 с после появления окна (`docs/perf/BUDGETS.md` § GUI: ≤ 120 МиБ на macOS) |
| Листинг 10 000 файлов | `mc-cli ls --stats <dir>`, критерий: время и пиковая память |
| Копирование 1 ГБ | `mc-cli cp <src> <dst>`, сравнение с `cp` и с `copy_file_range`-эталоном |
| Открытие zip 10 000 entries | `mc-cli ls zip://…`, criterion-бенч на парсинг центрального каталога |
| Отзывчивость UI | кадровый таймер egui, синтетический сценарий «навигация по 10k каталогу» |

Правила по коду — в `AGENTS.md` §2 (R1). Здесь дополнение по архитектуре:

- Горячий путь листинга: один `readdir` + `statx`/`lstat` батчем, без промежуточных `PathBuf`
  на каждый файл, без `String`-аллокаций для имён — `OsString`/`&OsStr`.
- Копирование — отдельный модуль `mc-vfs-local::copy` с тремя реализациями: `copy_file_range`
  (Linux), `clonefile`/`fcopyfile` (macOS), буферный fallback; выбор — по результату пробного
  вызова, а не по `cfg!`.
- Распаковка/упаковка — потоковая, без чтения архива целиком; индексация zip — ленивая.
- Любая операция с прогрессом — через `mc-job` (tokio-каналов нет, только `std::sync::mpsc`
  с ограничением или `crossbeam-channel`).
- Профилирование — по факту (flamegraph), а не заранее.

## 7. R2 — лёгкость: бюджеты и правила

- Зависимости: считать `cargo tree -e normal --prefix none | sort -u | wc -l` в CI; порог
  фиксируется в `docs/perf/BUDGETS.md`. Каждая новая зависимость — с обоснованием.
- Фичи: `default-features = false`; формат-крейты включаются feature-флагами, чтобы GUI-сборка
  не тянула ненужные форматы.
- Профиль release: `lto = "fat"`, `codegen-units = 1`, `strip = "symbols"`, `panic = "abort"`.
  Размер бинаря — в perf-gate.
- Никаких «фоновых сервисов»: таймеры/поллеры создаются явно и останавливаются вместе с задачей.
- Webview, Electron-подобные рантаймы, полный ICU, полный `tokio`, `openssl` — не используются
  без отдельного решения владельца.

## 8. R3 — стратегия тестов

Уровни:

1. **Модульные** (в каждом файле, `#[cfg(test)] mod tests`): на каждый метод, включая ошибки.
   Имена: `метод__условие__ожидание`.
2. **Property-based** (`proptest`): парсеры путей/URL, фильтры, конфиги, преобразования
   атрибутов, алгоритмы канонизации.
3. **Golden-фикстуры** (`docs/fixtures/`): эталонные выводы, сгенерированные Java-оригиналом
   (списки файлов, атрибуты, результаты фильтрации, содержимое архивов после распаковки).
   Сравнение — побайтово/по семантике; расхождения — только документированные.
4. **Интеграционные**: `mc-cli` + временные каталоги (`tempfile`), мок-серверы из `mc-testkit`
   (ftp, sftp, http, s3, smb) на localhost.
5. **Fuzzing** (`cargo-fuzz`): парсеры URL/путей, конфигов, архивных форматов (`zip`, `tar`,
   `iso`, `rpm`, `lst`).

Ворота (CI/локально, команды в `scripts/coverage.sh`):

```
cargo llvm-cov --workspace --all-targets --fail-under-functions 100 --fail-under-lines 95
```

Исключения: `#[cfg_attr(coverage_nightly, coverage(off))]` + запись в `docs/waivers.md`
(метод, причина, когда пересмотреть). Без записи этап не принимается.

## 9. R4 — стандарты кода

- `Cargo.toml` workspace: `[workspace.lints]` — `clippy::pedantic`, `clippy::nursery` (кроме
  шумных), `unsafe_code = "forbid"`; `missing_docs = "warn"`.
- `rustfmt.toml`: `max_width = 100`, `use_small_heuristics = "Max"`, `newline_style = "Unix"`.
- Ошибки: `thiserror` в библиотеках (`#[derive(Error)]` + `#[non_exhaustive]` где уместно),
  `anyhow` только в `mc-cli`/`mc-gui`/тестах.
- Публичные трейты — маленькие и объекто-безопасные (`dyn FileSystem`), без дженерик-взрыва.
- Время: `std::time::Instant`/`SystemTime`; никаких зависимостей от системного времени в
  «чистой» логике.
- Документация: `///` на каждый `pub`, формулы/инварианты — в `//!` на модуль.
- Безопасность на границах: распаковка архивов (zip-slip, бомбы — лимиты), пути с `..`,
  права доступа, сетевые данные — валидация и тесты.

## 10. Оценка объёма и калибровка

Формула (одинакова для всех этапов в `STAGES.md`):

```
Rust LOC (код)   ≈ 0,75 × Java LOC
Rust LOC (тесты) ≈ 0,75 × Rust LOC (код)
Итого LOC        ≈ 1,5 × Java LOC
1 этап           ≈ 1 млн токенов ≈ 4 000 строк Rust (код + тесты + итерации)
Этапов           = ceil(1,5 × Java LOC / 4 000)
```

Коэффициенты — предварительные. После этапа 0.1/1.1 замерить фактические токены и строки,
записать в `docs/JOURNAL.md` («Журнал калибровки») и поправить `Этапов` в сводной таблице `STAGES.md`.

<!---->

    Портируется 208 878 строк Java (216 969 − 8 091 не портируемых) → ≈ 313 тыс. строк Rust
    ≈ 78 этапов по 4 тыс. строк, плюс 4 этапа инфраструктуры (фаза 0) и 2 этапа сборки/релиза
    (фаза 12) → 90 этапов ≈ 90 млн токенов (±30 %). Это верхняя оценка: часть кода заменяется
    готовыми крейтами, а GUI — новый продукт, а не перевод.

Оценка считается для полного паритета. Урезанные варианты — в `STAGES.md` §«Минимальный
вертикальный срез».

## 11. Открытые вопросы (детально)

1. **GUI-стек — решено (этап 11.1).** `egui 0.38.1` + `eframe 0.38.1`, рендерер `wgpu`
   (Metal на macOS, Vulkan/GL на Linux; glow не используется — OpenGL на macOS deprecated).
   Обоснование: immediate-mode удобен для файловой таблицы, сплиттера, вкладок и контекстных
   меню; полный контроль темы в рантайме; один бинарь без системных рантаймов; вписывается в
   бюджет размера (факт 11.1: 6,14 МиБ). Альтернативы (`iced`, GTK4) отклонены. Темы — свой
   модуль в `mc-gui`: Material Design 3 и macOS-подобная (светлая/тёмная); сторонние
   theme-крейты не подключаются. RSS GUI на macOS пересмотрен на ≤ 120 МиБ
   (`docs/perf/BUDGETS.md`). Детали — `docs/phases/11.md`.
2. **Экзотические протоколы** (`ovirt`, `vsphere`, `hadoop`, `adb`, `registry`, `gdrive`,
   `onedrive`, `dropbox`, `gcs`, `bonjour`): 20,4 тыс. строк Java, ~7 этапов. Рекомендация —
   после MVP, каждое решение отдельно.
3. **SMB/NFS.** SMB: в Rust зрелого клиента нет; оценить `smb`-крейты и объём своего кода до
   этапа 7.1. NFS: вендоренный клиент в оригинале (24,3 тыс. строк с `sun-net-www`); рекомендация —
   свой минимальный NFSv3-клиент, потому что вендоренный код всё равно не переносится 1:1.
4. **Плагины.** `ExtensionManager` загружает JVM-классы; в Rust не переносится. В v1 — нет.
5. **Терминал.** `pty4j` + `jediterm` вне v1; в Rust — `portable-pty` + `alacritty_terminal`.
6. **Локализация.** 30 файлов `dictionary_*.properties` — использовать как есть (парсер
   `.properties` в `mc-translator`), не переводить в другой формат.
7. **Платформы.** macOS (arm64 + x86_64) и Linux (x86_64) — с первого этапа; Windows — после MVP.
8. **Имя/бренд.** `mucommander-rs`, бинарь `mc`. Товарные знаки авторов оригинала учесть при
   публикации.
9. **Git.** Репозиторий не инициализирован (на момент создания проекта). Инициализировать
   перед этапом 0.1.
