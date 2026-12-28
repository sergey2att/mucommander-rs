# STAGES — этапы реализации mucommander-rs

Нарезка проекта на фазы и этапы. Один **этап** — это одна порция работы агента
бюджетом **≈ 1 млн токенов** (≈ 4 000 строк Rust: код + тесты + итерации). Правила
требований и DoD — в `../AGENTS.md` §2–§4, оценки и коэффициенты — в `REFERENCE.md` §10.

## Как читать

- Статусы: `todo` → `in-progress` → `done`. `blocked` — с причиной в «Бэклоге».
- Текущий этап: **5.2** (статус `todo`).
- Перед началом этапа: убедиться, что его Java-источник указан и доступен.
- Если этап не влезает в 1 млн токенов — разбить его на подэтапы здесь же (например
  `4.3a`, `4.3b`) до начала работы.
- Оценка этапа = Java LOC того, что портируется, по формуле `1,5 × Java LOC / 4 000`.
  Для этапов фазы 11 (GUI) оценка завышена: immediate-mode GUI обычно компактнее Swing.

## Сводная таблица фаз

| Фаза | Что | Java LOC | Оценка Rust LOC | Этапов | Токенов, млн | Статус |
|---|---|---:|---:|---:|---:|---|
| 0 | Инфраструктура, базовые замеры, фикстуры | — | — | 4 | 4 | done |
| 1 | Фундамент: util, collections, runtime | 3 557 | 5 300 | 2 | 2 | done |
| 2 | Конфигурация: `mc-conf`, `mc-prefs` | 5 476 | 8 200 | 3 | 3 | done |
| 3 | Ввод-вывод: `mc-io` (commons-io) | 6 319 | 9 500 | 3 | 3 | done |
| 4 | VFS-ядро: `mc-vfs`, `mc-vfs-local`, `mc-vfs-api`, `mc-filter` | 23 808 | 35 700 | 9 | 9 | done |
| 5 | Форматы архивов: `mc-archive` + крейты + свой код для iso/ar/cpio/rpm/lst | 11 311 | 16 966 | 5 | 5 | in-progress |
| 6 | Базовые протоколы: ftp, http, sftp, s3, gcs, dropbox, onedrive, gdrive | 11 733 | 17 600 | 5 | 5 | todo |
| 7 | Тяжёлые протоколы: smb, nfs, vsphere, ovirt, adb, registry, hadoop, bonjour | 33 815 | 50 722 | 13 | 13 | todo |
| 8 | Сервисы и ядро без UI: job, search, bookmark, auth, snapshot, command, translator… | 22 756 | 34 134 | 9 | 9 | todo |
| 9 | Просмотрщики: text, binary, image, pdf | 8 242 | 12 400 | 4 | 4 | todo |
| 10 | Интеграция с ОС: linux, macos, windows | 6 947 | 10 400 | 3 | 3 | todo |
| 11 | GUI (новый, на egui) | 74 023 | 111 000 | 28 | 28 | todo |
| 12 | Сборка, упаковка, миграция настроек, приёмка | 891 | 1 300 | 2 | 2 | todo |
| **Итого** | | **208 878** | **≈ 313 000** | **90** | **≈ 90** | |

Не вошло в таблицу (не портируется, 8 091 строка): Swing-хелперы `commons-util/ui` (3 190),
третьи библиотеки в дереве оригинала `apache-bzip2` (3 975) + `sevenzipjbindings` (900) +
обёртка `jetbrains-jediterm` (26). Проверка: 216 969 − 8 091 = 208 878.

---

## Фаза 0. Инфраструктура (4 этапа)

| Этап | Содержание | Статус |
|---|---|---|
| 0.1 | Каркас workspace | done |
| 0.2 | Базовые замеры Java-оригинала | done |
| 0.3 | Тестовая инфраструктура и фикстуры | done |
| 0.4 | Бенч-харнесс и perf-gate | done |

### 0.1 Каркас workspace — `done`

- [x] `git init` (ветка `main`), `.gitignore` (`target/`, `.DS_Store`, `*.rs.bk`).
- [x] `Cargo.toml`: workspace, `resolver = "3"`, `[workspace.lints]` (pedantic + nursery,
  `unsafe_code = "forbid"`, `missing_docs = "warn"`), `[profile.release]` (`lto = "fat"`,
  `codegen-units = 1`, `strip = "symbols"`, `panic = "abort"`).
- [x] `rust-toolchain.toml` (канал `1.101.0`), `rustfmt.toml`, `clippy.toml`, `deny.toml`
  (лицензии из `REFERENCE.md` §2, `advisories`, `bans`, `sources`).
- [x] Файл лицензии GPL-3.0 (`COPYING`, текст GPL-3.0 из `LICENSE` оригинала).
- [x] Первый крейт `crates/mc-util` с одним методом (`non_blank`) и тестами — smoke-проверка пайплайна.
- [x] `.cargo/config.toml`: алиасы `t` (test), `lint` (clippy), `cov` (llvm-cov).
- [x] `scripts/check.sh`: fmt + clippy + test + deny.

**DoD**: `scripts/check.sh` зелёный на пустом workspace; `cargo fmt --check`,
`cargo clippy --workspace --all-targets -- -D warnings`, `cargo deny check` чистые;
smoke-крейт проходит покрытие 100 % функций.

### 0.2 Базовые замеры Java-оригинала — `done`

- [x] Собран/запущен оригинал из исходников (Gradle 9.9.3, OpenJDK 25.0.2; `runJpms --args="-h"`
  даёт `build/runJpms/args.txt` без открытия GUI, замеры — прямым запуском `java @args.txt`).
- [x] `scripts/bench-java.sh` + `scripts/bench-java/Bench.java`: холодный старт, RSS в покое,
  листинг 10 000 файлов, копирование 1 GiB, открытие zip 10 000 entries.
- [x] `docs/perf/BUDGETS.md`: таблица «Java-оригинал → цель Rust», методика и вывод скрипта.

**DoD**: выполнено — числа с методикой в `docs/perf/BUDGETS.md` (старт 906 мс, RSS 312,9 МиБ,
листинг 12,7 / 286,5 мс, копирование 1 GiB 436,4 мс, zip 19,8 мс), скрипт воспроизводим.

### 0.3 Тестовая инфраструктура и фикстуры — `done`

- [x] Крейт `mc-testkit`: `TempDir`, детерминированные байты (`deterministic_bytes`),
  `fixtures_dir()`/`fixture_path()`; трейт-моки и мок-серверы — по мере появления самих
  интерфейсов (фазы 4, 6, 8), заранее не создавались.
- [x] `scripts/gen-fixtures.sh` + `scripts/gen-fixtures/Fixtures.java`: снимает эталонные
  выводы с оригинальных классов — листинг с атрибутами/правами, результаты фильтров,
  канонизация путей, содержимое zip/tar после распаковки, строки локализации (en/ru/de).
- [x] `docs/fixtures/`: входные спецификации, golden-файлы, `README.md` (как обновлять).
- [x] `scripts/coverage.sh` (`cargo llvm-cov --workspace --all-targets --fail-under-functions 100
  --fail-under-lines 95`) и шаблон `docs/waivers.md` (активных исключений нет).

**DoD**: выполнено — `listing/listing.tsv` снят с Java-оригинала и воспроизведён
`crates/mc-util/tests/listing_fixture.rs`; coverage-gate проходит (100 % функций,
100 % строк; 13 функций / 66 строк).

### 0.4 Бенч-харнесс и perf-gate — `done`

- [x] Бенч-харнесс `criterion 0.7` (dev-only, `default-features = false`, только
  `cargo_bench_support`): smoke-бенч `crates/mc-util/benches/non_blank.rs`
  (`mc_util/non_blank`, ≈ 4,8 мкс); бенчи `mc-io`/`mc-vfs` добавляются в фазах 3–4 в
  `crates/*/benches/` (в виртуальном workspace корневого bench-таргета нет).
- [x] `mc-cli` (бинарь `mc`) + `mc-sys-proc` (`libc 0.2`, `getrusage`): `mc --stats [PATH]`
  — smoke-операция листинга каталога, печатает `operation=list_dir`, `elapsed_ms`,
  `peak_rss_kib`, `entries`; также `--help`/`--version`.
- [x] `scripts/perf-gate.sh`: release-сборка, старт (`hyperfine` 2.0, 200 запусков,
  `--shell=none`), размер бинаря, пиковая RSS (`mc --stats`, медиана 5), criterion-бенчи
  (median из `estimates.json`), число normal-зависимостей; сравнение с
  `docs/perf/baseline.tsv` (порог регрессии 5 %) и бюджетами из `docs/perf/BUDGETS.md`;
  отчёт — `docs/perf/report.md`.
- [x] `docs/perf/baseline.tsv` + `report.md`: smoke-baseline (Apple M4, macOS 27.3):
  старт 1,17 мс, бинарь 319 360 Б (311,9 КиБ), RSS 1 584 КиБ (1,55 МиБ), бенч ≈ 4,8 мкс,
  normal-зависимостей 5 (лимит 40); `--update-baseline` перезаписывает baseline.

**DoD**: выполнено — `scripts/perf-gate.sh` проходит на smoke-бинаре (PASS); отчёт в
`docs/perf/report.md`; пороги и методика — в `docs/perf/BUDGETS.md`; `hyperfine 2.0`
ставится `cargo install hyperfine --locked` (brew в этой среде заблокирован песочницей).

---

## Фаза 1. Фундамент (2 этапа)

Java: 3 557 строк (`commons-util` без `ui/*` 2 424 + `commons-collections` 378 +
`commons-runtime` 755) → Rust ≈ 5 300 → 2 этапа.

| Этап | Содержание | Java-источник | Статус |
|---|---|---|---|
| 1.1 | `mc-util`: строки, байты, коллекции, кольцевой буфер, xml-хелперы | `commons-util/src/main/java/com/mucommander/commons/util/*` (без `ui/`), `commons-collections` | done |
| 1.2 | `mc-runtime`: ОС, версии, окружение | `commons-runtime/src/main/java/com/mucommander/commons/runtime/*` | done |

### 1.1 `mc-util` — `done`

- [x] `mc_util::string`: `is_null_or_empty`, `equals` (null-safe, case-sensitive/insensitive),
  `parse_int_def`, `capitalize`, `flatten`, `ends_with_ignore_case`, `starts_with_ignore_case`,
  `bytes_to_hex_str`; позиционные char[]-варианты `matches`/`endsWith` не портированы
  (покрываются `str::ends_with` и `ends_with_ignore_case`).
- [x] `mc_util::collections::Pair` — простая generic-пара.
- [x] `mc_util::circular_buffer`: `CircularByteBuffer` (ёмкость, блокирующая/неблокирующая запись,
  растущий `infinite`, `clear`, `available`/`space_left`/`size`) + `Reader`/`Writer`
  (`Read`, `Write`, `mark`/`reset`, `skip`, `close`, `Drop` закрывает половину),
  `BufferOverflowException` в `mc_util::error` (конвертируется в `io::Error` с downcast).
  Вместо `Thread.sleep(100)` — `Mutex` + `Condvar`; `split()` вместо пары `getInputStream`/`getOutputStream`.
- [x] `mc_util::locale::normalize_language_tag` — замена `LocaleUtils.forLanguageTag`
  (нормализация `_` → `-`; тип `Locale` появится в `mc-translator`, этап 8.3).
- [x] `mc_util::xml`: `XmlAttributes` (упорядоченный, повторное `add` обновляет значение),
  `XmlWriter` (декларация UTF-8, DOCTYPE, отступ 4 пробела, CDATA, комментарии, escaping
  `& " ' < >`; вывод побайтово повторяет Java-оригинал), `escape`.
- [x] `mc_util::cache::LruCache` — объединённые `LRUCache` + `FastLRUCache`: LRU-вытеснение,
  опциональный TTL, очистка истёкших перед вытеснением, время передаётся явно (`Instant`).
- [x] Оценена наблюдаемость из `commons-collections`: `Enumerator` не нужен (итераторы std),
  `AlteredVector`/`VectorChangeListener` не портировались (потребители — Swing-списки и
  менеджеры закладок/креденшелов; в Rust/GUI состояние обновляется явно — канал событий
  добавится вместе с реальным потребителем, см. бэклог).
- [x] Тесты: 84 unit-теста (имена `метод__условие__ожидание`, включая ветви ошибок),
  11 doctests, интеграционный `listing_fixture`, `CircularByteBuffer` — proptest на 96 кейсов
  против наивной модели (`VecDeque` + правила mark/reset), тесты блокирующих потоков,
  `infinite`/resize, mark/reset, skip, close/Drop; `XmlWriter` — побайтовые golden-строки
  и ошибки I/O.
- [x] `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`, `cargo deny check` — чисто; покрытие `mc-util` 100 % функций
  (191/191), 100 % строк; общий гейт `scripts/coverage.sh` — 100 % функций / 99,94 % строк.

**DoD**: выполнено; отложенное зафиксировано в журнале и бэклоге (`CollectionUtils.reverse`
заменён `Iterator::rev()`, локаль-зависимое сравнение `StringUtils.equals(..., Locale)` —
после выбора collation для сортировки имён/переводов, счётчики hit/miss LRU-кэша в оригинале
отключены и не портированы).

### 1.2 `mc-runtime` — `done`

- [x] `mc_runtime::os::Os`: `Linux, MacOs, Windows, Bsd, Other`, `parse` (JVM `os.name`,
  `uname -s`, `std::env::consts::OS`), `current` (по `std::env::consts::OS`),
  `is_unix_based` (как в оригинале `Other` тоже считается UNIX-подобным).
- [x] `mc_runtime::version`: `Version` (`major.minor.patch`, разбор с пропуском ведущего
  текста и хвоста, `Ord`, вывод без нулевых хвостов), `OsVersion` (семейство + версия,
  `UNKNOWN`, именованные константы Windows 7–11 и macOS 10.7–26, `parse`, `current` с
  кэшем `OnceLock`), `ComparableRuntimeProperty` → `Ord` + методы
  `is_current`/`is_current_or_lower`/`is_current_lower`/`is_current_or_higher`/
  `is_current_higher` с прежней семантикой.
- [x] Определение версии без JVM (`platform.rs`): macOS — `sw_vers -productVersion` с
  запасным `uname -r`; Linux — `/proc/sys/kernel/osrelease` с запасным `uname -r`;
  Windows — `cmd /C ver` (WinAPI отложен до этапа Windows, `ponytail`-комментарий);
  прочие Unix — `uname -r`.
- [x] `mc_runtime::runtime`: `Arch` (`X86_64`, `Arm64`, `X86`, `Arm`, `Other`; алиасы
  `amd64`/`aarch64`, `is_amd64`/`is_arm64` — замена
  `JavaVersion.isAmd64Architecture/isArm64Architecture`) и `RuntimeInfo` (`os`,
  `os_version`, `arch`, `cores`; `current()` на `std::thread::available_parallelism()`);
  сам `JavaVersion` про JVM не портировался.
- [x] 42 unit-теста (ошибки `command_stdout`, невалидные/переполненные строки, сравнение
  порогов; реальная ОС — только самосогласованные проверки `current`), 3 proptest-свойства
  (round-trip, порядок, отсутствие паник), 967 строк Rust; покрытие `mc-runtime` 100 %
  функций / 98,79 % строк, общий гейт 100 % функций / 99,81 % строк; `check.sh` и
  `cargo deny check` зелёные; новых normal-зависимостей нет (`proptest` — dev-only, уже в
  workspace lock).

**DoD**: выполнено; отложенное зафиксировано в журнале и бэклоге (Windows API —
после MVP, вместо JVM `JavaVersion` — `RuntimeInfo`).

---

## Фаза 2. Конфигурация (3 этапа)

Java: 5 476 (`commons-conf` 3 772 + `preferences` 1 704) → Rust ≈ 8 200 → 3 этапа.

| Этап | Содержание | Java-источник | Статус |
|---|---|---|---|
| 2.1 | `mc-conf` модель: `Configuration`, `ValueList`, `ValueIterator`, `ConfigurationSection`, события | `commons-conf/…/Configuration.java`, `ValueList.java`, `ValueIterator.java`, `ConfigurationSection.java`, `ConfigurationEvent.java`, `ConfigurationListener.java` | done |
| 2.2 | `mc-conf` I/O: читатели/писатели XML и property-подобного формата, builder, источники, форматы ошибок | `commons-conf/…/XmlConfigurationReader.java`, `XmlConfigurationWriter.java`, `ConfigurationReader*.java`, `FileConfigurationSource.java`, `ConfigurationBuilder.java`, `DefaultConfigurationBuilder.java` | done |
| 2.3 | `mc-prefs`: пользовательские настройки, бэкапы, каталог настроек, миграция структуры | `mucommander-preferences/src/main/java/com/mucommander/conf/*`, `mucommander-preferences/…/io/backup/*` | done |

### 2.1 `mc-conf` модель — `done`

- [x] Создан крейт `mc-conf` (zero normal-зависимостей): `Configuration` —
      синхронизированное `Mutex`-дерево секций и переменных, `Send + Sync`.
      Значения — строки (как в Java: круговая совместимость файлов настроек),
      списки — представление строки `ValueList`, типизированные геттеры/сеттеры
      разбирают `i32`/`i64`/`f32`/`f64`/`bool`.
- [x] `ConfigurationSection` (публичная вместо package-private): `get/set/remove_variable`,
      `add/get/remove_section`, `variable/section_names`, `has_*`, `is_empty`, `clear`;
      порядок обхода — лексикографический (`BTreeMap`) для детерминированного вывода
      писателя. Пустое/пробельное значение удаляет переменную с Java-семантикой
      `trim()` (символы `<= U+0020`, NBSP не пробел).
- [x] `Configuration`: доступ по точкам через `StringTokenizer(name, ".")`
      (пустые сегменты пропускаются, имя без сегментов становится переменной корня),
      `rename_variable` (события удаления и установки), `clear` без событий,
      `get_or_set_*` (пишут значение по умолчанию и шлют событие, как
      `getVariable(name, default)` Java), отсутствующая переменная в типизированных
      геттерах даёт `0`/`false`/`None`. Опустевшие секции подчищаются при
      `remove_variable` (как `prune`), но не при `set_variable` — как в оригинале.
- [x] `ValueList`/`ValueIterator`: семантика `java.util.StringTokenizer`
      (разделитель — множество символов, пустые токены пропускаются, пробелы
      сохраняются, пустой разделитель → один токен), `value_at`, типизированные
      `*_value_at`, `value_iterator` с типизированными `next_*_value`, `join`.
      `Deref<Target=[String]>`, `From<Vec<String>>`.
- [x] `ConfError` (ручной `Error`, без `thiserror`, как `mc-util::error`):
      `IndexOutOfBounds`, `InvalidInteger`, `InvalidFloat`.
- [x] Числа разбираются по правилам Java: целые — строгий `parse`, дробные —
      `trim()` (символы `<= U+0020`), суффиксы `f/F/d/D`, `NaN`/`Infinity` с знаком;
      Rust-расширения (`inf`, `nan`, `Infinityf`) отвергаются. Форматирование
      `f32`/`f64` — кратчайшее round-trip (`Debug`) с Java-написанием `NaN`/`Infinity`;
      экспоненциальная запись Java (`1.0E7`) и hex-float литералы — см. бэклог.
- [x] События: вместо `ConfigurationListener` с weak-ссылками —
      `Configuration::subscribe() -> Receiver<ConfigurationEvent>` (ограниченный
      `sync_channel` ёмкостью 64). Отправка неблокирующая `try_send`: при
      переполнении событие для медленного подписчика отбрасывается, отключившийся
      подписчик удаляется. В событии нет ссылки на `Configuration` (в Rust это
      потребовало бы циклических ссылок); доступны `variable`, `value` и
      типизированные геттеры `ConfigurationEvent`.
- [x] Golden-фикстуры `docs/fixtures/conf/values.tsv` (65 кейсов разбора/формата)
      и `operations.tsv` (54 шага операций + события), режим `conf` в
      `scripts/gen-fixtures.sh`, интеграционный тест
      `crates/mc-conf/tests/conf_fixture.rs` сверяет все строки побайтово.
- [x] Отложено: `remove<Type>Variable`-перегрузки Java (не используются в
      оригинале), `ConfigurationBuilder`/читатели/писатели/источники/фабрики —
      этап 2.2; выбор XML-парсера (`quick-xml` или свой) — по замеру «до» в 2.2.
- [x] Тесты: 97 unit-тестов + 1 proptest (`ValueList::parse` против наивного
      токенайзера) + 2 golden-fixture теста; покрытие `mc-conf` 100 % функций
      (225) / 99,91 % строк (1175, 1 пропущенная строка), workspace-гейт
      100 % функций / 99,85 % строк; `check.sh`, `cargo deny check` зелёные;
      normal-зависимостей не добавлено (dev-only `proptest`/`mc-testkit`).

**DoD**: выполнено; отложенное и расхождения зафиксированы в журнале и бэклоге
(нет `remove<Type>Variable`, экспоненциальный формат float, hex-float; событие без
ссылки на конфигурацию; порядок секций детерминированный).

### 2.2 `mc-conf` I/O — `done`

- [x] `mc-conf::xml`: собственный XML-парсер (без зависимостей: `quick-xml` не подключали —
      свой быстрее Java-оригинала, см. замер ниже) с семантикой `XmlConfigurationReader`:
      корень не входит в имена секций, лист — переменная с `trim()` по символам `<= U+0020`
      (NBSP сохраняется), пустые листья игнорируются, секции с вложенными элементами,
      текст родителя игнорируется; поддержаны декларация/PI, комментарии, CDATA, DOCTYPE
      (включая внутреннее подмножество без разбора сущностей), атрибуты, сущности
      `&amp; &lt; &gt; &quot; &apos;` и числовые ссылки, самозакрывающиеся теги,
      нормализация `CRLF`/`CR` → `LF`, ошибки формата с номером строки/колонки.
- [x] `XmlConfigurationWriter` реализует `ConfigurationBuilder` и побайтово повторяет
      вывод SAX-трансформера Java: декларация с `standalone="yes"`, отступ 4 пробела,
      пустые корень/секция/переменная самозакрываются, `& < >` и `\r` экранируются,
      `0x7F..=0x9F` и символы выше `U+FFFF` пишутся `&#N;`, остальной Unicode и кавычки —
      как есть; недопустимые для XML control-символы дают `ConfIoError::Writer`.
- [x] `mc-conf::properties`: читатель/писатель property-формата с семантикой
      `java.util.Properties.load(Reader)` / `store(Writer)` (без комментария с датой для
      детерминизма): комментарии `#`/`!`, продолжение строки обратной косой чертой
      (кроме строк-комментариев), разделители `=`/`:`/пробел, `\t \n \r \f \uXXXX`
      (суррогатные пары собираются в UTF-8; непарные — ошибка формата), `CRLF`/`CR`/`LF`;
      ключи с точками раскладываются по секциям.
- [x] `ConfigurationBuilder` (с no-op методами по умолчанию) + `DefaultConfigurationBuilder`,
      `ConfigurationReader`, `ConfigurationSource`, `FileConfigurationSource` (UTF-8;
      `reader/writer/exists/path`), `ConfIoError` (`Io`, `Format` с `Option` строки/колонки,
      `Structure`, `Writer`, `Display`/`Error::source`, `From<io::Error>`).
- [x] `Configuration`: `read`/`read_with`/`read_from`/`read_from_with`,
      `write`/`write_xml`/`write_with`/`write_to`/`write_to_xml`; чтение удерживает
      блокировку дерева на весь разбор (как Java `synchronized read`), создаёт пустые
      секции, шлёт события только при изменении значений; запись обходит переменные и
      секции лексикографически, пропуская пустые секции. Для полей дерева добавлены
      `ConfigurationSection::ensure_path`/`set_variable_at_path` (без аллокации пути на
      каждую переменную).
- [x] Golden-фикстуры: `docs/fixtures/conf/xml/{basic,empty,empty_items}.xml` (побайтовый
      вывод Java-писателя), `xml_reader.tsv` (37 кейсов), `properties_reader.tsv` (32),
      `properties_writer.tsv` (9); режим `conf` в `scripts/gen-fixtures.sh` и
      `Fixtures.java` расширены, README фикстур обновлён. Rust-тесты
      `tests/io_fixture.rs` (6 тестов) сверяют все файлы/кейсы, включая чтение
      `basic.xml` и побайтовую перезапись.
- [x] Fuzz: цели `fuzz/fuzz_targets/{xml_reader,properties_reader}.rs` (cargo-fuzz,
      `libfuzzer-sys`) + `fuzz/README.md`; каталог исключён из workspace. В окружении нет
      `cargo-fuzz`/nightly, поэтому сам `cargo-fuzz` не запускался; в `cargo test` идут
      proptest-проверки `tests/fuzz_robustness.rs` (5 свойств: произвольные строки/байты
      не паникуют, property-escape round-trip через читатель + 1 тест секций).
- [x] Замер выбора XML-парсера (Apple M4 / macOS 27.3, OpenJDK 25, 5000 секций × 10
      переменных = 50 000 переменных, 2 511 765 байт, 21 прогон после 3 прогрева):
      Java `XmlConfigurationReader` + `Configuration` — медиана 12,913 мс (min 12,539;
      JAXP с `-Djdk.xml.totalEntitySizeLimit=0`, по умолчанию падает на лимите 100 000);
      свой парсер — 5,542 мс (min 5,430) только парсер и 11,300 мс (min 11,009) с
      заполнением `Configuration`. Свой парсер быстрее и не добавляет зависимостей.
- [x] Тесты: `cargo test -p mc-conf --lib` — 159 тестов (включая 1 прежний proptest),
      плюс `conf_fixture` 2, `io_fixture` 6, `fuzz_robustness` 6; покрытие `mc-conf`
      100 % функций (437) / 99,36 % строк (2 988, 19 пропущенных — защитные ветви),
      workspace-гейт 100 % функций (748) / 99,55 % строк; `check.sh`, `coverage.sh`,
      `cargo deny check` зелёные; normal-зависимостей не добавлено.
- [x] Отложено: `ConfigurationReaderFactory`/`ConfigurationWriterFactory` (рефлексии нет —
      формат передаётся в `read_with`/`write_with`), произвольные `Charset` в
      `FileConfigurationSource` (только UTF-8), непарные суррогаты property-формата
      (ошибка вместо хранения в UTF-16), запуск `cargo-fuzz` в nightly/CI.

**DoD**: выполнено; отложенное и расхождения зафиксированы в журнале и бэклоге
(свой XML-парсер быстрее Java; property-формат добавлен и покрыт golden-фикстурами;
фабрики заменены явными параметрами; UTF-8 only; непарные суррогаты — ошибка).

### 2.3 `mc-prefs` — `done`

- [x] Создан крейт `mc-prefs` (normal-зависимости: `mc-conf`, `mc-runtime`):
      `preference` — `MuPreference` из 58 настроек в порядке `MuPreference.values()`,
      метки `label()`/`Display`/`from_label()` (порт `getByLabel`), умолчания
      `defaults::*` (порт констант `DEFAULT_*`; `enable_system_notifications(os)` для
      зависящего от ОС умолчания), `AppearanceMode` (`from_config_value` повторяет
      `fromString`: trim по символам `<= U+0020`, `equalsIgnoreCase`, неизвестное/null →
      `Light`) и `SystemIconsPolicy` (`never`/`applications`/`folders`/`always`).
- [x] `backup`: `backup_path` (`<файл>~`), `open_reader` (читает резервную копию, если
      она существует, обычный файл и строго больше цели; отсутствующая цель считается
      размером 0 — как `BackupInputStream`), `BackupWriter` (`create`, `Write` с флагом
      ошибки, `finish`/`finish_with_backup`: при ошибках записи цель не перезаписывается;
      иначе цель удаляется, копируется `~`, затем `~` удаляется — как `BackupOutputStream`).
- [x] `prefs::Preferences` (порт `MuPreferences`): путь к файлу + `Configuration` под
      `Mutex`, `Send + Sync`; `new`/`with_os` (проверка, что путь не каталог —
      `PrefsError::NotAFile`, как `MuConfigurationFile`), `set_file`, `exists`,
      `read` (через бэкап-ридер, затем миграция пяти старых плоских ключей:
      `show_hidden_files`, `auto_size_columns`, `show_toolbar`, `show_status_bar`,
      `show_command_bar` → секции; старое значение перезаписывает новое, как
      `renameVariable`), `write` (оставляет только `MuPreference`, удаляет
      `macosx.screen_menu_bar` не на macOS, пишет XML с корнем `preferences` через
      `BackupWriter`; дерево заменяется отфильтрованным, как в Java). Типизированные
      `set_*`/`get_*_or` (get-or-set с записью умолчания и событием), nullable
      `get_string`, `get_list`, сырые `get_variable`/`get_boolean_variable`/`remove_variable`,
      `subscribe()`.
- [x] `paths` (порт `PlatformManager` + `UserPreferencesDir`): `default_preferences_folder`
      (macOS `~/Library/Preferences/muCommander`; Windows `%APPDATA%/muCommander` с
      запасным `~/muCommander`; Unix `$XDG_CONFIG_HOME/mucommander` или `~/.mucommander`),
      `prepare_preferences_folder` (миграция `~/.mucommander` → XDG-каталог, если цели
      ещё нет; создание `create_dir_all`), `ensure_folder`, `preferences_file`
      (`preferences.xml`), `snapshot_file` (`snapshot.xml`), `credentials_folder` /
      `ensure_credentials_folder` (`.credentials`).
- [x] `PrefsError` (`Io`, `Config(ConfIoError)`, `NotAFile`), `Display`/`Error::source`,
      `From<io::Error>`/`From<ConfIoError>`.
- [x] Golden-фикстуры `docs/fixtures/prefs/`: `preferences.tsv` (58 меток в порядке
      Java), `enums.tsv` (25 кейсов `AppearanceMode`/`SystemIconsPolicy`/`getByLabel`),
      `defaults.tsv` (51 публичная константа `MuPreferences`), `backup.tsv` (10 кейсов
      записи/чтения), `legacy_preferences.xml` (ручной вход) + `migration_read.tsv`
      (66 ключей после `read`), `write_mac.{tsv,xml}` / `write_nonmac.{tsv,xml}`
      (фильтрация и побайтовый канонический XML), `folders.tsv` (macOS/Unix-пути и
      XDG-миграция). `scripts/gen-fixtures/Fixtures.java` (режимы `prefs` и
      `prefs-folder`) + `scripts/gen-fixtures/PrefsProbe.java` (доступ к
      package-private `MuPreferences.read/write`), скрипт `gen-fixtures.sh` обновлён;
      `crates/mc-prefs/tests/prefs_fixture.rs` сверяет всё побайтово/по состоянию.
- [x] Тесты: 58 unit-тестов (включая ошибки I/O, запись недопустимого для XML значения,
      бэкапы, права/каталоги, миграцию, события), 3 proptest-свойства
      (`tests/fuzz_robustness.rs`), 8 golden-fixture тестов; всего 69 тестов.
      Покрытие `mc-prefs` 100 % функций (133) / 99,61 % строк (1037, 4 пропущенных —
      защитные ветви), workspace 100 % функций (881) / 99,56 % строк; `check.sh`,
      `coverage.sh`, `cargo deny check` зелёные; новых внешних normal-зависимостей нет
      (только `mc-conf`, `mc-runtime`; `cargo tree -e normal` считает 9 крейтов вместе
      с workspace-членами, бюджет ≤ 40).
- [x] Отложено/отличия: нет статического синглтона `MuConfigurations`/`PlatformManager`
      и чтения env внутри `mc-prefs` (пути и окружение передаёт вызывающий код —
      обёртка появится в `mc-app`); `MuPreferences.write` при ошибке сериализации
      удаляет частичный `~` (в Java `close()` мог перенести частичный файл на цель);
      Windows-ветка каталога настроек проверена unit-тестами, но не golden-фикстурой
      (Java `FileFactory` не разбирает Windows-пути на Unix-JVM); `MuSnapshotFile`
      сведён к `paths::snapshot_file` (сам snapshot — этап 8.8).

**DoD**: выполнено; отложенное и расхождения зафиксированы в журнале и бэклоге
(нет глобального состояния, ошибка сериализации безопаснее Java, Windows-путь без
golden-фикстуры, `MuPreferenceAPI`-перегрузки разведены по именам).

---

## Фаза 3. Ввод-вывод `mc-io` (3 этапа)

Java: 6 319 (`commons-io`) → Rust ≈ 9 500 → 3 этапа.

| Этап | Содержание | Java-источник | Статус |
|---|---|---|---|
| 3.1 | Потоки и счётчики: `Bounded*`, `Counter*`, `Filtered*`, `MultiOutputStream`, `Checksum*`, `BufferPool`, `StreamUtils`, `FileUtils`, `RandomAccess*` | `commons-io/…/io/*.java` (верхний уровень) | done |
| 3.2 | Кодировки и бинарные утилиты: `base64/`, `bom/`, `EncodingDetector`, `ByteUtils`, `BinaryDetector`, `security/` | `commons-io/…/io/base64/*`, `bom/*`, `security/*`, `EncodingDetector.java`, `ByteUtils.java`, `BinaryDetector.java` | done |
| 3.3 | Остаток: `ThroughputLimitInputStream`, `FailSafePipedInputStream`, `FixedByteArrayOutputStream`, `SinkOutputStream`, `SilenceableOutputStream`, интеграционные тесты | оставшиеся классы `commons-io` | done |

### 3.1 Потоки — `done`

- [x] Добавлен крейт `mc-io` (3 604 строки Rust: `src` 3 139, тесты 419,
  бенчмарк 46): `bounded` (`Bounded`, `BoundedInputStream`,
  `BoundedOutputStream`, предел `Option<u64>` вместо `-1`, ошибка
  `StreamOutOfBoundException` через `io::Error::downcast_ref`), `counter`
  (`ByteCounter` на `Arc`+`Mutex`, `CounterInputStream`/`CounterOutputStream`),
  `checksum` (`Digest`, `Crc32`, `Adler32`, `ChecksumInputStream`/
  `ChecksumOutputStream`; заменяют `security/*MessageDigest`, `MuProvider`
  не нужен), `buffer_pool` (`BufferPool` только для `Vec<u8>`, экземпляр
  вместо глобального static), `stream_utils` (`copy_stream*`, `copy_chunk*`,
  `skip_fully`, `read_up_to`), `random_access` (трейты `RandomAccess`,
  `RandomAccessRead`, `RandomAccessWrite`; `BlockRandomInputStream` над
  `BlockSource`; `BufferedRandomOutputStream`), `multi_output`, `file_utils`
  (`normalize_with_nfd` на `unicode-normalization 0.1`,
  `default-features = false`), `error` (`FileTransferError`/`Exception`).
- [x] Golden-фикстуры `docs/fixtures/io/checksums.tsv` (4 случая) и
  `streams.tsv` (13 случаев), режим `io` в `Fixtures.java`/`gen-fixtures.sh`;
  `crates/mc-io/tests/io_fixture.rs` сверяет с Java-оригиналом, `proptest` —
  CRC32/Adler32 против наивных реализаций, копирование/лимиты и NFD.
- [x] Бенчмарки `crates/mc-io/benches/io.rs`: `mc_io/buffer_pool_64k`
  ≈ 7,3 нс (возврат буфера из пула), `mc_io/stream_utils_copy_100mib`
  ≈ 1,93 мс (≈ 52 ГиБ/с, копирование в прогретую память на M4);
  `docs/perf/baseline.tsv` обновлён (+2 бенча, normal-зависимостей 11).
- [x] Всё, что даёт stdlib, не дублировалось: `read_fully` → `Read::read_exact`,
  `read_until_eof` → `io::copy`, `read_as_string` → `read_to_string`,
  `fill_with_constant` → `io::repeat(value).take(len)`; `BoundedReader`,
  `Filtered*`, `RandomGeneratorInputStream`, `transcode` и `mark`/`reset`/
  `available`/`close` не портированы (причины — в журнале и бэклоге).

**DoD**: выполнено; 102 теста (95 unit + 5 proptest + 2 fixture), покрытие
`mc-io` 100 % функций (278) / 99,50 % строк, workspace 100 % функций (1 159) /
99,55 % строк; `check.sh`, `coverage.sh`, `cargo deny check`, `perf-gate.sh`
зелёные; отложенное и расхождения зафиксированы в журнале и бэклоге.

### 3.2 Кодировки и утилиты — `done`

- [x] `mc-io::base64` (свой код без зависимостей; `base64`-крейт не подключался):
      `Base64Table` (`new`/`create_table` с `Base64Error`, `encoding_table`,
      `padding_char`) и четыре статические таблицы `STANDARD_TABLE`,
      `URL_SAFE_TABLE` (padding `.`), `FILENAME_SAFE_TABLE`, `REGEXP_SAFE_TABLE`;
      функции `encode`/`encode_string`/`decode`/`decode_as_bytes` с вариантами
      `*_with_table`, потоки `Base64InputStream`/`Base64OutputStream`
      (`write_padding`, `finish`, переносы `\r\n` после 76 символов как в Java,
      буфер вывода 8 КиБ). Неалфавитные символы в декодере отбрасываются как в
      оригинале, padding проверяется строже (`xxxx`/`xxx=`/`xx==`, данные после
      padding — `InvalidData`; расхождение с багом Java — в бэклоге).
- [x] `mc-io::bom`: пять констант (`UTF8_BOM`, `UTF16_BE_BOM`, `UTF16_LE_BOM`,
      `UTF32_BE_BOM`, `UTF32_LE_BOM`, `SUPPORTED_BOMS`) с сигнатурами и алиасами
      `BOMConstants`; `Bom::get_instance` (канонические имена и алиасы без учёта
      регистра), `detect_bom` (самый длинный префикс), `BomInputStream` (чтение
      до 4 байт, поглощение BOM/возврат ведущих байт, retry на `Interrupted`),
      `BomWriter` (ленивая запись BOM, кодирование UTF-8/UTF-16/UTF-32) и
      `BomReader` (BOM или кодировка по умолчанию; `read_to_string` с заменой
      битых последовательностей на `U+FFFD`).
- [x] `mc-io::byte_utils`: `set_bit` и `to_hex_string` (нижний регистр);
      `checksum` переиспользует `to_hex_string` вместо дубликата.
- [x] `mc-io::binary_detector`: `guess_binary` (NUL-байт; UTF-16/UTF-32 BOM —
      текст; UTF-8 BOM поглощается, остаток проверяется на NUL) и
      `guess_binary_reader` (не более 1024 байт).
- [x] `mc-io::encoding_detector`: минимальный детектор без ICU —
      `detect_encoding`/`detect_encoding_reader` (до 4096 байт; `< 4` → `None`,
      BOM, UTF-16 без BOM по нулевым байтам, валидный UTF-8 с неполной
      последовательностью на границе), `detectable_encodings` (5 имён).
      Расхождения с ICU (ASCII → `UTF-8` вместо `ISO-8859-1`, legacy-кодировки
      → `None`) осознанные.
- [x] `security/*` проверен: `ChecksumMessageDigest`, `CRC32MessageDigest`,
      `Adler32MessageDigest` уже заменены трейтом `Digest` и `Crc32`/`Adler32` в
      этапе 3.1, `MuProvider`/JCA не портировался; отдельного кода не добавлено.
- [x] Golden-фикстуры `docs/fixtures/io/`: `base64.tsv` (27), `bom_stream.tsv`
      (15), `bom_writer.tsv` (10), `bom_instance.tsv` (18), `bom_reader.tsv` (7),
      `binary.tsv` (32), `byte_utils.tsv` (7), `encoding.tsv` (9 — только случаи,
      где ICU и минимальный детектор совпадают); `Fixtures.java` (режим `io`)
      расширен на 384 строки.
- [x] Тесты: `mc-io` — 175 (155 unit + 10 proptest + 10 fixture; добавлено 60
      unit, 5 proptest, 8 fixture); proptest — round-trip Base64 по всем таблицам,
      отсутствие паник декодера/детекторов, снятие BOM и replay, round-trip
      `BomWriter`/`BomReader`. Покрытие `mc-io` 100 % функций (415) / 99,56 %
      строк, workspace 100 % функций (1 296) / 99,56 % строк; `check.sh`,
      `coverage.sh`, `cargo deny check` зелёные; normal-зависимостей не
      добавлено (по-прежнему 11 из 40).
- [x] Отложено: полный ICU-подобный детектор и legacy-кодировки; `BomReader`/
      `BomWriter` для произвольных `Charset` и потоковый `Reader<char>`;
      побайтовая совместимость с багом padding Java; `mark`/`reset`/`available`/
      `close` Base64-потоков и `off/len`-перегрузки.

**DoD**: выполнено; отложенное и расхождения зафиксированы в журнале и бэклоге
(свой Base64/BOM без зависимостей; 5 BOM-сигнатур, а не 6 из текста этапа;
минимальный детектор без ICU; строгий padding; Unicode-only `BomReader`/
`BomWriter`).

### 3.3 Остаток и интеграция — `done`

- [x] Проверены оставшиеся классы `commons-io`:
      - `ThroughputLimitInputStream` — единственный нужный вне GUI (вызывается из
        `TransferFileJob`, лимит меняется из `ProgressDialog`) — портирован в
        `mc_io::throughput`: `ThroughputLimitInputStream` и разделяемый
        `ThroughputLimiter` (`new`, `with_limit`, `with_limiter`, `get_ref`/`get_mut`/
        `into_inner`, `limiter`, `throughput_limit`, `set_throughput_limit`,
        `set_underlying_input_stream`, `skip`, `Read`); лимит — `Option<u64>`
        (`None` без ограничения, `Some(0)` блокирует, `Some(n)` — `n` байт в секунду),
        окно — монотонная секунда `Instant`, ожидание — `Mutex` + `Condvar`;
      - `FailSafePipedInputStream` — в оригинале не используется нигде (поиск по
        всему клону находит только сам класс) — не портирован (бэклог);
      - `FixedByteArrayOutputStream` — не используется в оригинале; запись в
        `&mut [u8]` покрывает сценарий — не портирован;
      - `SinkOutputStream` — используется только в тесте `BoundedOutputStream` и
        закомментированном коде `FTPFile`; заменяется `std::io::sink()` — не
        портирован;
      - `SilenceableOutputStream` — используется только
        `SwingFileIconProviderImpl` (Swing-GUI, в egui-порте не нужен) — не
        портирован.
- [x] Расхождения `ThroughputLimitInputStream` с Java (подробно в `//!` модуля и
      бэклоге): пустые `read`/`skip` не блокируют даже при `Some(0)`; `NUL`
      учитывается (`if (i > 0)` в Java терял `0x00`); `skip` вычитывает байты в
      буфер (у `Read` нет `skip`); `set_underlying_input_stream` возвращает прежний
      поток (в Rust закрытие — `Drop`); `available`/`mark`/`reset`/`close` не
      портированы.
- [x] Golden-фикстура `docs/fixtures/io/throughput.tsv` (7 кейсов: без лимита,
      лимит 1000, `read`/`skip`, обрезка чтения по квоте, смена лимита после чтения,
      подмена потока, обрезка `skip`) снята Java-харнессом (`Fixtures ... io`,
      `writeIoThroughput`); `crates/mc-io/tests/io_fixture.rs` сверяет с оригиналом.
- [x] Интеграционные тесты `crates/mc-io/tests/integration.rs` (3 сценария):
      конвейер на реальных файлах (`CounterInputStream` + `ThroughputLimitInputStream`
      + `ChecksumOutputStream` + `CounterOutputStream` + `BoundedInputStream`),
      round-trip BOM/Base64 через `MultiOutputStream` и `ThroughputLimitInputStream`,
      блокировка читающего потока при лимите `Some(0)` и разблокировка из другого
      потока через `ThroughputLimiter`.
- [x] Тесты: `mc-io` — 194 (170 unit + 10 proptest + 11 fixture + 3 интеграционных;
      добавлено 15 unit + 1 fixture + 3 интеграционных). Покрытие `mc-io` 100 %
      функций (453) / 99,56 % строк, workspace 100 % функций (1 334) / 99,58 %
      строк; `check.sh`, `coverage.sh`, `cargo deny check`, `perf-gate.sh` зелёные;
      новых зависимостей нет (11 из 40).

**DoD**: выполнено; из пяти классов остатка портирован только нужный вне GUI
(`ThroughputLimitInputStream`), остальные вычеркнуты с обоснованием в журнале и
бэклоге; расхождения зафиксированы; фаза 3 закрыта (3 этапа из 3).

---

## Фаза 4. VFS-ядро (9 этапов)

Java: 23 808 (`commons-file` 21 052 + `protocol-api` 233 + `viewer-api` 484 +
`os-api` 2 039) → Rust ≈ 35 700 → 9 этапов. Это **сердце проекта**.

| Этап | Содержание | Java-источник | Статус |
|---|---|---|---|
| 4.1 | Инварианты VFS и типы: `File`, `FileSystem`, `FileURL`, схема/путь/`PathCanonizer`, `DefaultSchemeParser`, `DefaultSchemeHandler` | `commons-file/…/FileURL.java`, `SchemeParser.java`, `DefaultSchemeParser.java`, `SchemeHandler.java`, `PathCanonizer.java`, `DefaultPathCanonizer.java` | done |
| 4.2 | `mc-vfs` хендл файла: `AbstractFile` (базовые операции, свойства, сравнение, `equals`/`hashCode`-семантика) | `commons-file/…/AbstractFile.java` | done |
| 4.3 | Атрибуты и права: `FileAttributes`, `FilePermissions`, `PermissionBits`, `PermissionType`, `SimpleFilePermissions`, `SimpleFileAttributes`, `MutableFileAttributes`, `SyncedFileAttributes` (`FileOperation` и `FileError::UnsupportedOperation` уже в 4.2) | `commons-file/…/FileAttributes.java` и смежные | done |
| 4.4 | `FileFactory`, провайдеры и реестр схем, `Credentials`, `AuthenticationType`, `AuthException`, `DummyFile`, `ProxyFile`, `CachedFile` | `FileFactory.java`, `Auth*.java`, `Credentials.java`, `DummyFile.java`, `ProxyFile.java`, `CachedFile.java` | done |
| 4.5 | Локальная ФС: `mc-vfs-local` (`LocalFile`, `LocalProtocolProvider`, `SpecialWindowsLocation`, `UNCFile`, мониторинг изменений) | `commons-file/…/protocol/local/*`, `MonitoredFile.java`, `ModificationDateBasedMonitoredFile.java` | done |
| 4.6 | Быстрые пути копирования/перемещения: `copy_file_range`/`clonefile`/fallback, реф-линки, лимиты, прогресс | новые модули `mc-vfs-local::copy`, `mc-vfs::ops` | done |
| 4.7 | Фильтры: `mc-filter` (37 классов `commons-file/filter` → предикаты и комбинаторы) | `commons-file/…/filter/*` | done |
| 4.8 | Утилиты VFS: `FileUtils`, `MimeTypes`, `MacOsSystemFolder`, `CachedFile`, `compat`, `icon` | `commons-file/…/util/*`, `MimeTypes.java` | done |
| 4.9 | Приёмка VFS: CLI-харнесс (`mc-cli`), сверка с Java-оригиналом на golden-фикстурах, perf-замеры листинга/копирования, fuzz URL/путей | `protocol-api`, `viewer-api`, `os-api` + всё выше | done |

### 4.1 Инварианты VFS — `done`

- [x] Крейт `mc-vfs` (0 внешних normal-зависимостей): `FileUrl` (`FileURL`),
      `SchemeParser`/`SchemeHandler` и их реализации по умолчанию,
      `DefaultPathCanonizer`, `Credentials`/`AuthenticationType`, `UrlError`,
      `url_codec` (`URLEncoder`/`URLDecoder` UTF-8), имена схем `protocol`.
- [x] URL-модель `scheme://[login[:password]@]host[:port][/path][?query]`
      сохранена: `FileUrl::parse` выбирает обработчик по схеме и разбирает
      локальные/`~`/UNC-пути; `path`/`filename`, `parent`, `realm` (включая
      SMB-реalm до share), properties, `equals_with`/`Hash` (схема и host без
      регистра, один завершающий разделитель и стандартный порт не различаются,
      путь — с регистром кроме Windows), `to_string_with` с маскировкой пароля.
- [x] Явный `SchemeRegistry` вместо статического реестра Java: `new`/`default`,
      `register`/`unregister`/`registered_handler`/`handler_for`/
      `default_handler`; `with_builtin_handlers(home)` регистрирует `file`,
      `find`, `ftp`, `sftp`, `hdfs`, `http`, `s3`, `webdav`, `https`, `webdavs`,
      `nfs`, `vsphere`, `smb` (парсеры `DefaultSchemeParser` с `parse_query`,
      `SearchSchemeParser`, `DefaultSchemeHandler` с realm-стратегиями).
- [x] `DefaultPathCanonizer` повторяет `DefaultPathCanonizer.canonize` (включая
      `~`-замену и сохранение разделителей), но не зацикливается на
      самоссылочной замене `~` (в Java — бесконечный цикл).
- [x] Golden-фикстуры `docs/fixtures/url/urls.tsv` (65 кейсов разбора, частей,
      `toString*`, `parent`, `realm`) и `url/codec.tsv` (24 кейса
      `URLEncoder`/`URLDecoder`) сняты Java-харнессом (`Fixtures ... url`,
      `scripts/gen-fixtures.sh`); `crates/mc-vfs/tests/url_fixture.rs` сверяет
      их и существующую `canonizer/canonizer.tsv` с оригиналом.
- [x] Proptest `crates/mc-vfs/tests/properties.rs` (5 свойств: отсутствие паник
      парсера/декодера, round-trip структурированных URL и `url_codec`,
      чистота и идемпотентность канонизации); fuzz-цель
      `fuzz/fuzz_targets/file_url.rs` добавлена в `fuzz/Cargo.toml` и README.
- [x] Тесты `mc-vfs`: 77 (68 unit + 5 proptest + 4 fixture); покрытие `mc-vfs`
      100 % функций (185) / 98,6 % строк, workspace 100 % функций (1 519) /
      99,45 % строк; `check.sh`, `coverage.sh`, `cargo deny check` зелёные.
- [x] Отложено/расхождения: трейты `File` и `FileSystem` из строки этапа
      отнесены к 4.2 (`AbstractFile` → `File`/`FileHandle`) и 4.4 (провайдеры +
      реестр схем) — их контракт определяется теми этапами; `FileUrl` не
      кэширует `hashCode` (вычисляется по требованию); Windows-ветки
      `DefaultSchemeParser` (`C:\…`, `\\host\share`) собраны под
      `cfg(windows)` и golden с Unix-JVM не покрыты (бэклог); `cargo-fuzz`
      в окружении не запускался (нет nightly/cargo-fuzz).

**DoD**: выполнено; URL-модель и канонизация совпадают с Java-оригиналом на
golden-фикстурах (`url/urls.tsv`, `url/codec.tsv`, `canonizer/canonizer.tsv`),
парсер покрыт proptest + fuzz-целью, глобальных статических реестров нет.

### 4.2 `AbstractFile` — `done`

- [x] Крейт `mc-vfs` пополнился модулем `file` (2 578 строк с unit-тестами):
      объект-безопасный трейт `File` (`url`, `resolve_url`/`resolve_canonical`,
      свойства, потоки, операции, `mkfile`, `copy_stream`, `root`/`volume`,
      `is_file_operation_supported`) и клонируемая обёртка `FileHandle`
      (`Arc<dyn File>` + `custom_extension`) с финальными методами оригинала:
      `get_child`/`get_child_silently`/`get_direct_child`, `mkdir_child`/
      `mkfile_child`/`mkdirs`, `copy_to`/`move_to`/`delete_recursively`,
      `is_parent_of`, `equals_canonical`, `compare_paths`, `java_hash_code`,
      `calculate_checksum`, `add/remove_trailing_separator`, проверки предусловий
      копирования/переименования.
- [x] `DummyFile` (базовый `File`-контракт без прав) и `FileOperation` +
      `FileError::{Io, Url, UnsupportedOperation, Transfer}` добавлены в 4.2;
      `FileError` заменяет `UnsupportedFileOperationException`/`IOException`/
      `FileTransferException`, `FileOperation` — `FileOperation` Java.
- [x] `equals`/`hashCode`: `PartialEq`/`Hash` `FileHandle` сравнивают URL с
      credentials и properties (`FileUrl::equals_with(true, true)`);
      `FileUrl::java_hash_code`/`FileHandle::java_hash_code` воспроизводят
      `FileURL.hashCode` (путь без завершающего разделителя, схема/host в нижнем
      регистре, стандартный порт, query, логин credentials без пароля, сумма
      хешей properties). В `AbstractFile`/`FileURL` Java нет `compareTo` —
      вместо него `java_string_compare`/`FileHandle::compare_paths` дают порядок
      Java `String.compareTo` по кодовым единицам UTF-16 (включая не-BMP).
- [x] Golden-фикстуры `docs/fixtures/file/`: `cases.tsv` (вход),
      `methods.tsv` (свойства `DummyFile`/`AbstractFile`, включая точный
      `hashCode`), `pairs.tsv` (`equals`/`equalsCanonical`/`hash_equal`/порядок
      `compareTo` для пар, credentials и properties) и `extensions.tsv`
      (`AbstractFile.getExtension(String)`) сняты Java-харнессом (`Fixtures ...
      file`, +122 строки в `Fixtures.java`); `crates/mc-vfs/tests/file_fixture.rs`
      сверяет их побайтово.
- [x] Proptest `crates/mc-vfs/tests/properties.rs` расширен двумя свойствами:
      `java_string_compare` против `encode_utf16().cmp()` и
      согласованность `FileHandle` equality/hash на случайных URL.
- [x] Тесты `mc-vfs`: 118 (104 unit + 7 proptest + 4 fixture `url` + 3 fixture
      `file`; +41); покрытие `mc-vfs` 100 % функций, строки 98,6 % -> 99,37 %,
      `file.rs` 100 % функций/строк; workspace 100 % функций (1 783) / 99,55 %
      строк; `check.sh`, `coverage.sh`, `cargo deny check` зелёные. Внешних
      зависимостей не добавлено; внутри workspace `mc-vfs` теперь зависит от
      `mc-io` (потоки/чексуммы).
- [x] Отложено/расхождения: методы прав (`getPermissions*`, `changePermission*`)
      — 4.3; `FileFactory`/фабричный резолвер (`resolve_url`/`resolve_canonical`
      — шов провайдера), `getAncestor*` (`ProxyFile`) — 4.4; `MonitoredFile` —
      4.5; перегрузки `ls(FileFilter)`/`ls(FilenameFilter)` сделаны в 4.7
      (`mc_filter::ls`); `getJavaNetURL`, иконки,
      `getParentArchive`, `underlying_file_object` — 4.8/позже; в Java
      `AbstractFile` нет `compareTo` (см. бэклог); `removeTrailingSeparator` не
      паникует на `"\\"` при разделителе `"\\"` (в Java `StringIndexOutOfBounds`
      на `charAt(-1)`) и удаляет разделитель целиком, а не один UTF-16 символ;
      `java_hash_code` на Windows понижает регистр пути для контракта `equals =>
      hash` (в Java `pathEquals` регистр игнорирует, а `hashCode` — нет);
      `copy_stream`/`calculate_checksum` закрывают потоки через `Drop`, а не
      `close()`, и `calculate_checksum` сбрасывает `Digest` (как фактически
      делает Java `MessageDigest.digest()`).

**DoD**: выполнено; базовые операции, свойства, `equals`/`hashCode` и
Java-порядок сравнения совпадают с оригиналом на golden-фикстурах
(`file/methods.tsv`, `file/pairs.tsv`, `file/extensions.tsv`), покрытие
`mc-vfs` — 100 % функций и 99,37 % строк, `scripts/check.sh` зелёный.

### 4.3 Атрибуты и права — `done`

- [x] В `mc-vfs` добавлены модули `permissions` (505 строк с unit-тестами) и
      `attributes` (677 строк с unit-тестами): `PermissionAccess`/`PermissionType`
      (порядок `values`/`reverse_values` и значения 1/2/4, сдвиги 0/1/2),
      `PermissionBits` (`int_value` по умолчанию считает 9 бит как
      `IndividualPermissionBits`; `GroupedPermissionBits` хранит целое),
      `FilePermissions` (`mask`) + константы `FULL/EMPTY_PERMISSION_*` и
      `EMPTY/DEFAULT_FILE/DEFAULT_DIRECTORY_PERMISSIONS`,
      `SimpleFilePermissions` (`new`/`with_mask`/`with_mask_bits`/
      `from_permissions`, `pad_permissions`/`pad_permissions_int`),
      `format_permissions` (строка `rwxr-xr-x` с маской и префиксом `l`/`d`/`-`),
      `FileAttributes`/`MutableFileAttributes`, `SimpleFileAttributes` (default,
      сеттеры, `from_file`) и `SyncedFileAttributes` (TTL, ленивое обновление по
      геттерам, `update_attributes`, callback в конструкторе).
- [x] `File`-трейт дополнен правами: `permissions`, `changeable_permissions`,
      `change_permission`, дефолтный `change_permissions(int)` по маске
      изменяемых бит и `permissions_string`; `FileHandle` получил финальные
      `change_permissions_with(FilePermissions)`, `import_permissions` и
      `import_permissions_with` (паддинг `padPermissions`); `DummyFile`
      возвращает `EMPTY_FILE_PERMISSIONS`/`EMPTY_PERMISSION_BITS` и
      `UnsupportedOperation(CHANGE_PERMISSION)`.
- [x] Golden-фикстуры `docs/fixtures/file/`: `permissions.tsv` (688 строк: все
      512 значений с полной маской, 9 масок × 16 значений и `dir`/`symlink` с
      масками, включая Windows-подобную `0200`; `bits` и
      `getPermissionsString`), `pad_permissions.tsv` (10), `attributes.tsv`
      (4: default/сеттеры/`from_file`/очистка) и `synced_attributes.tsv`
      (11 сценариев: `updateNow`, ленивое обновление, `ttl < 0`,
      пере-включение TTL, ручной `updateAttributes`, сеттеры без сброса срока,
      `updateExpirationDate`) сняты Java-харнессом (`Fixtures ... file`, +356
      строк в `Fixtures.java`); `crates/mc-vfs/tests/permissions_fixture.rs`
      (330 строк) сверяет их.
- [x] Proptest `crates/mc-vfs/tests/properties.rs` расширен двумя свойствами:
      биты/int/формат `SimpleFilePermissions` на произвольных 9-битных
      значениях и масках и слияние `pad_permissions` с целочисленной
      перегрузкой.
- [x] Тесты `mc-vfs`: 146 (126 unit + 9 proptest + 4 `url` + 3 `file` +
      4 `permissions`; +28); покрытие `mc-vfs` 100 % функций (576) / 100 % строк
      (4 234), `permissions.rs` и `attributes.rs` — 100 % функций и строк,
      workspace 100 % функций (1 910) / 99,57 % строк; `check.sh`,
      `coverage.sh`, `cargo deny check` зелёные. Внешних зависимостей не
      добавлено.
- [x] Отложено/расхождения: `IndividualPermissionBits` сведён к дефолтному
      `PermissionBits::int_value`; `SimpleFileAttributes`/`SyncedFileAttributes`
      возвращают снимки значений (`String`/`SimpleFilePermissions`) вместо
      Java-ссылок, `SyncedFileAttributes` получает callback вместо абстрактного
      класса и держит состояние под мьютексом (флаг `isUpdating` не нужен);
      `is_symlink` у `SyncedFileAttributes` не запускает обновление, а сеттеры
      не сбрасывают срок — как в Java; перегрузка
      `changePermissions(FilePermissions)` названа `change_permissions_with`;
      ACL не моделируются (как и в оригинале: права — биты + маска, Windows
      read-only — бит `0200` в `LocalFile`, ACL-SMB — отдельный провайдер);
      Windows-биты и `LocalFilePermissions` — этап 4.5 (бэклог #40).

**DoD**: выполнено; права и атрибуты сверены с Java-оригиналом на golden-фикстурах
(`file/permissions.tsv`, `file/pad_permissions.tsv`, `file/attributes.tsv`,
`file/synced_attributes.tsv`), `permissions.rs`/`attributes.rs` — 100 % покрытия
функций и строк, `scripts/check.sh` зелёный.

### 4.4 Фабрика и провайдеры — `done`

- [x] В `mc-vfs` добавлены модули `factory` (499 строк с unit-тестами) и
      `proxy` (1 040 строк с unit-тестами): `ProtocolProvider`
      (`get_file(FileUrl) -> Result<FileHandle, FileError>`) и
      `FileFactory = SchemeRegistry`; `SchemeRegistry` получил
      `register_protocol`/`unregister_protocol`/`protocol_provider`/
      `is_registered_protocol`/`protocols`, `set_default_authenticator`/
      `default_authenticator`, `get_file`/`get_file_with_parent`/`get_file_with`/
      `get_file_from_location`, `get_temporary_folder`/`get_temporary_file` и
      псевдоуникальный суффикс имени перед расширением. Имена протоколов
      приводятся к нижнему регистру, `protocols()` отсортирован (`BTreeMap`),
      `FileError::UnsupportedProtocol` печатает Java-сообщение
      `Unsupported file protocol: <scheme>`.
- [x] `credentials.rs`/`error.rs`: трейт `CredentialStore` (замена
      `Authenticator`: `authenticate(&mut FileUrl)`, `Send + Sync`),
      `AuthException` (`new`/`with_message`, `url`, `message`), варианты
      `FileError::Auth(Box<AuthException>)` (бокс — чтобы не раздувать
      `FileError`) и `FileError::UnsupportedProtocol(String)`;
      `Credentials::java_hash_code` (UTF-16 хеш логина, как Java), а
      `Credentials::masked_password` исправлен на семантику Java-regex `.`
      (эмодзи — один `*`; `\n`/`\r`/`\u0085`/`\u2028`/`\u2029` не
      заменяются). Аутентификация вызывается только для схем с
      `AuthenticationType != NoAuthentication` и без credentials, и никогда
      для схемы `file`; явный `None`-authenticator отключает и значение по
      умолчанию.
- [x] `proxy.rs`: `ProxyFile` (конкретная делегирующая обёртка всех методов
      `File`; в Java был абстрактным базовым классом) и `CachedFile` (ленивое
      потокобезопасное кэширование геттеров через `OnceLock`/`Mutex` с
      `recurse_instances`; ошибки `root`/`free_space`/`total_space`/
      `resolve_canonical` не кэшируются). В трейт `File` добавлены `as_any()` и
      `proxied_file()` (по умолчанию `None`); в `FileHandle` —
      `ancestor`/`has_ancestor`/`top_ancestor`/`ancestor_of::<T>`/
      `has_ancestor_of::<T>`. `DummyFile` и тестовый `MockFile` реализуют
      `as_any`; `DummyFile` по-прежнему заглушка с `resolve_url`/
      `resolve_canonical` на встроенном реестре (провайдеры решают это в 4.5+).
- [x] Golden-фикстуры `docs/fixtures/factory/`: `credentials.tsv` (12),
      `auth_exception.tsv` (5), `proxy.tsv` (2 сценария, 42 колонки),
      `cached.tsv` (24 метода), `cached_recursion.tsv` (8),
      `file_factory.tsv` (10 сценариев: регистрация протокола + 9 сценариев
      фабрики) — режим `factory` в `Fixtures.java`
      (+893 строки) и `scripts/gen-fixtures.sh`; потребитель
      `crates/mc-vfs/tests/factory_fixture.rs` (1 295 строк, 7 тестов).
- [x] Proptest `tests/properties.rs` расширен двумя свойствами: равенство/
      хеш/маскирование `Credentials` и делегирование равенства/путей/предков
      `ProxyFile`/`CachedFile` на случайных URL.
- [x] Тесты `mc-vfs`: 181 (152 unit + 11 proptest + 4 `url` + 3 `file` +
      4 `permissions` + 7 `factory`; +35); покрытие `mc-vfs` 100 % функций
      (850) / 99,55 % строк (5 723, 26 пропущенных — защитные ветви и
      panic-ветви тестов), workspace 100 % функций (2 184) / 99,56 % строк;
      `check.sh`, `coverage.sh`, `cargo deny check` зелёные. Внешних
      зависимостей не добавлено; `mc-vfs` не знает о конкретных протоколах.
- [x] Отложено/расхождения: `FileFactory` не разбирает путь по компонентам и
      не оборачивает архивы (`ArchiveFormatProvider`, `wrapArchive`) — этап
      5.1; `FilePool` (weak-кэш экземпляров) не портирован; `instantiationParams`
      отсутствуют (параметры провайдера — его внутреннее дело); перегрузки
      `getFile(...)`, возвращающие `null` при `IOException`, не портированы
      (всегда `Result`); `getTemporaryFile` без `deleteOnExit`; `getAncestor(Class)`
      проверяет точный тип через `Any`, а не `isAssignableFrom` (в Rust нет
      наследования); `CachedFile` не использует рефлексию `java.io.FileSystem`
      (заменит `LocalFile` в 4.5), делегирует `is_file_operation_supported`
      вместо разбора аннотаций, кэширует снимок `SimpleFilePermissions` и
      реализует `getCanonicalFile` через `canonical_path`/`resolve_canonical`
      (`CachedFile::resolve_canonical` кэширует по локации); при
      `recurse_instances = false` и совпадении канонического пути с абсолютным
      `FileHandle::canonical_file` возвращает сам `CachedFile`, а не
      нижележащий файл, как Java; `Credentials.equals(null)` для пустых
      credentials заменён обычным Rust `PartialEq` (сравниваются только
      `Credentials`).

**DoD**: выполнено; фабрика/провайдеры/аутентификация и прокси-файлы сверены
с Java-оригиналом на golden-фикстурах (`factory/*.tsv`), покрытие `mc-vfs` —
100 % функций и 99,55 % строк, `scripts/check.sh` зелёный.

### 4.5 Локальная ФС — `done`

- [x] Новые крейты `mc-sys-fs` (320 строк с unit-тестами: `access(2)`,
      `statvfs`, `getpwuid_r`/`getgrgid_r`; `unsafe` только здесь) и
      `mc-sys-watch` (426 строк: `inotify` на Linux, `kqueue`/`EVFILT_VNODE` на
      macOS/BSD, безопасный fallback на остальных платформах).
- [x] Крейт `mc-vfs-local` (3 525 строк `src` с unit-тестами, 308 тестов,
      bench 41):
  - `LocalFile` (`LocalFile.java`): путь хранится как `PathBuf` (`OsString`,
    без потерь для не-UTF-8 имён) + строка `abs_path`; macOS NFD-нормализация;
    `from_url`/`from_absolute_location`; `name`/`absolute_path`/
    `canonical_path` (через `std::fs::canonicalize`), `separator`, `root`/
    `is_root` (Unix — наследуются от `File`), `parent`/`set_parent` с ленивым
    кэшем `ParentCache`, `exists`/`is_directory`/`is_symlink`/`is_hidden`/
    `can_read`/`size`/`date`/`change_date`, `owner`/`group` (ленивый `OnceLock`,
    только успешные значения), `can_get_owner`/`can_get_group`,
    `permissions`/`changeable_permissions`/`change_permission`,
    `children()` — один `readdir` без `stat` на элемент (быстрый путь, дети
    создаются из готового `PathBuf`, `parent()` ленивый из URL), `mkdir`,
    `delete`, `rename_to` (общие `check_rename_prerequisites` из `mc-vfs` +
    `std::fs::rename`, на Unix заменяет существующий), потоки
    `input_stream`/`output_stream`/`append_output_stream`/
    `random_access_input_stream`/`random_access_output_stream` (свой
    `RandomAccess` поверх `File`, `set_length` усекает/расширяет нулевым
    байтом с восстановлением позиции, FIFO отвергается до открытия),
    `free_space`/`total_space` (`statvfs`, `0` при ошибке как Java),
    `copy_remotely_to` — `UnsupportedOperation`; `LocalFile::path()` заменяет
    `getUnderlyingFileObject`.
  - `LocalFile::get_volumes()` (macOS — подкаталоги `/Volumes`; прочие Unix —
    `/` и известные ФС из `/proc/mounts`; плюс home и `~/Desktop`),
    `get_user_home` (`HOME`/`USERPROFILE`), `has_root_drives`,
    `guess_removable_drive` (Unix — `false`).
  - Права: `LocalFilePermissions` отдаёт только пользовательские биты через
    `access(2)` (маска `0700`); `changePermission` меняет только бит
    владельца (`0400`/`0200`/`0100`), как `File.setReadable/setWritable/
    setExecutable(boolean)` (подтверждено golden); Windows-маска `0200` и
    read-only — под `cfg(windows)`.
  - `LocalProtocolProvider` (`ProtocolProvider`, `register` в `SchemeRegistry`,
    на Windows при host != `localhost` создаёт `UncFile`), `UncFile` (модель
    `\\host\share[\...]` платформонезависима и покрыта unit-тестами; на
    Unix файловые операции относительные, провайдер создаёт `UncFile` только на
    Windows), `SpecialWindowsLocation` (пять CLSID, делегирование `DummyFile`,
    `is_directory() == true`, `name`/`absolute_path` — CLSID; в Rust —
    конструкторы вместо статических полей).
- [x] Мониторинг изменений: в `mc-vfs` добавлен модуль `monitor` (258 строк):
      трейт `FileMonitor`, `ModificationDateMonitor`
      (`ModificationDateBasedMonitoredFile`), `MonitoredFile` (обёртка над
      `FileHandle` + стратегией), `File::monitor()` (по умолчанию дата) и
      `FileHandle::to_monitored_file()` (разворачивает цепочку `ProxyFile`/
      `CachedFile` до реального файла). В `mc-vfs-local` —
      `LocalMonitoredFile`: `start_watch` регистрирует каталог в
      `DirWatcher`, `is_changed(periodic_check)` при `periodic_check == false`
      сначала сравнивает дату (как Java), затем опрашивает события;
      `stop_watch` закрывает дескриптор; при не-каталоге/ошибке наблюдателя —
      откат на сравнение даты.
- [x] `mc-vfs` дополнительно: свободные `check_copy_prerequisites`/
      `check_copy_remotely_prerequisites`/`check_rename_prerequisites` для
      реализаций `File::rename_to` без `FileHandle` источника;
      `CountingFile` получил изменяемую `date` для тестов мониторинга.
- [x] Golden-фикстуры `docs/fixtures/local/`: `local.tsv` (16 строк: корень
      `<ROOT>` + все пути `listing/tree.tsv` — `name`, оба `absolute_path`,
      `canonical_path` с токенами `<ROOT>`/`<TMP>`, `separator`, флаги,
      `perm_int`/`perm_mask`/`perms`/`changeable_mask`, `exists`,
      `parent_absolute`, `root_url`) и `permissions_ops.tsv` (8 кейсов
      `changePermission` с режимом после вызова, включая ошибки `GROUP`/
      `OTHER`) — режим `local` в `Fixtures.java` (+125 строк) и
      `scripts/gen-fixtures.sh`; потребитель
      `crates/mc-vfs-local/tests/local_fixture.rs` (+3 теста), включая сверку
      `listing/listing.tsv` через `LocalFile.children()`.
- [x] Proptest `tests/properties.rs` (случайные абсолютные пути из сегментов:
      нормализация из локации и из `FileUrl` совпадает, имя и путь
      согласованы, нет `//`); критерий-бенч `benches/listing.rs`
      (`mc_vfs_local/list_dir_10k`, 10 000 файлов): **5,31 мс** (бюджет R1
      ≤ 40 мс, Java-оригинал 12,7 мс warm / 286,5 мс cold); baseline
      perf-gate обновлён (`deps_crates` 12 → 15 — три новых workspace-крейта,
      внешних зависимостей не добавлено: `libc` уже был).
- [x] Тесты: `mc-vfs-local` 98 (94 unit + 3 golden + 1 proptest),
      `mc-vfs` 189 (+8 monitor), workspace 901; покрытие workspace 100 %
      функций (2 576) / 99,27 % строк; `scripts/check.sh`, `scripts/coverage.sh`,
      `cargo deny check`, `scripts/perf-gate.sh` зелёные.
- [x] Отложено/расхождения: Windows-ветки (`cfg(windows)`: корневые диски
      `C:\`, `MoveFileEx`, `GetDriveType`, hidden-атрибут, UNC-маршрутизация,
      `USERPROFILE`, read-only права) не проверялись на Windows-раннере —
      бэклог #48; `ReadDirectoryChangesW` не реализован (откат на дату) — #48;
      `isSystem()` локальных файлов сейчас `false` (`MacOsSystemFolder` —
      4.8, `Kernel32` — после MVP) — #49; `getVolumes()` возвращает
      детерминированный `Vec` без дубликатов (в Java — неупорядоченный
      `HashSet`), на Linux читается только `/proc/mounts` (FreeBSD
      `/sbin/mount -p` и диски Windows не портированы) — #50; `ls(фильтры)` —
      4.7 (`mc_filter::ls`, бэклог #55); `getCanonicalPath()` при ошибке `canonicalize` возвращает `absPath`
      (как Java), для несуществующих путей семантика `std::fs::canonicalize`
      может отличаться от Java; `MonitoredFile` не реализует `File` (хранит
      `FileHandle`, доступный через `proxied()`); `SpecialWindowsLocation` —
      конструкторы вместо статических полей; ошибки наблюдателя не логируются
      (в Java — `LOGGER.warn` + `false`).

**DoD**: выполнено; `LocalFile` и права сверены с Java-оригиналом на golden
(`listing/listing.tsv`, `local/local.tsv`, `local/permissions_ops.tsv`),
покрытие workspace 100 % функций (2 576) / 99,27 % строк, листинг 10 000
файлов — 5,31 мс (бюджет 40 мс), `check.sh`, `coverage.sh`, `cargo deny check`
и `perf-gate.sh` зелёные; Windows-ветки (`cfg(windows)`) не проверены на
Windows-раннере (бэклог #48).

### 4.6 Быстрые пути копирования — `done`

- [x] Платформенные вызовы в `mc-sys-fs` (единственное место с `unsafe`, у
      каждого вызова `// SAFETY:` и тест): Linux `copy_file_range(2)` и
      `ioctl(FICLONE)` (реф-линк), macOS `clonefile(2)` и `fcopyfile(3)` с
      `COPYFILE_DATA`, Windows `CopyFileExW`; на остальных платформах —
      заглушки `Unsupported` (ветки Linux/Windows на этой машине не
      исполнялись — бэклог #53).
- [x] `mc-vfs::ops` (новый модуль, 1 222 строки с тестами): `CopyOptions`
      (`strategy: Auto/Reflink/Buffered`, `append` — resume с пропуском уже
      скопитых байт, `buffer_size` с приведением к 64–256 КиБ, по умолчанию
      128 КиБ, `throughput_limit`, `integrity_check` по Adler32,
      `preserve_date`, `preserve_permissions`), `CopyStats`, `CopyMethod`,
      `CopyMonitor`/`NoopMonitor`, `copy_file`, `move_file`. Порядок как в
      `TransferFileJob.copyFile`: проверка совпадения канонических путей →
      `copyRemotelyTo` → быстрый путь провайдера
      `File::copy_file_fast` → потоковый fallback с
      `ThroughputLimitInputStream`, прогрессом/отменой (`Interrupted`),
      дозаписью и сохранением даты/прав (ошибки игнорируются, как в Java).
      `FileHandle::copy_to` для файлов теперь идёт через `ops::copy_file`.
- [x] `mc-vfs-local::copy` (новый модуль, 512 строк с тестами):
      `CopyStrategy::Auto` пробует реф-линк (для файлов ≥ 1 МиБ — на мелких
      `clonefile`+rename оказался медленнее потока), затем системное
      копирование (`fcopyfile`/`copy_file_range`/`CopyFileEx`), затем
      буферный fallback; `Reflink` требует реф-линк, `Buffered` — поток;
      `append` и лимит скорости всегда идут потоком с прогрессом по чанкам.
      Реф-линк создаёт временный файл рядом с приёмником и атомарно
      переименовывает его поверх цели; выбор пути — по фактическому
      результату вызова, а не по `cfg!`. `LocalFile::copy_file_fast`
      разворачивает прокси через `top_ancestor` и делегирует сюда для
      локального приёмника.
- [x] Интеграционные тесты `crates/mc-vfs-local/tests/copy_ops.rs` (4):
      сквозное `ops::copy_file` с LocalFile (быстрый путь, прогресс, дата),
      все стратегии и resume, `move_file` через rename, рекурсивное
      `FileHandle::copy_to` по дереву каталогов.
- [x] Бенчмарки `crates/mc-vfs-local/benches/copy.rs` (criterion, добавлены в
      perf-gate и baseline): 1 ГиБ — `Auto` 0,181 мс (реф-линк) против
      буферного fallback 656,5 мс (≈1 560 МиБ/с); 10 000 мелких файлов —
      `Auto` 770,0 мс, `Buffered` 568,5 мс. Для сравнения на той же машине:
      `cp` 1 ГиБ ≈ 0,53 с (медиана 3), `cp` 10 000 файлов ≈ 1,66 с, Java
      `AbstractFile.copyTo` 1 ГиБ — 436,4 мс (этап 0.2). Бюджет R1
      (≥ 90 % скорости `cp`) выполняется на основном пути `Auto` с большим
      запасом; буферный fallback в criterion — устойчивый режим (10 копий
      подряд после прогрева), на коротком прогоне он паритетен Java
      (уточнено в 4.9). Числа и методика — в `docs/perf/BUDGETS.md`, baseline
      обновлён.
- [x] Тесты: `mc-sys-fs` 13 (+5), `mc-vfs` 205 (+16 unit в `ops`),
      `mc-vfs-local` 108 unit (+14) + 4 интеграционных (всего 116, +18);
      всего workspace 940 тестов; покрытие workspace 100 % функций (2 755) / 99,18 % строк
      (`mc-vfs::ops` 100 % функций / 99,07 % строк, `copy.rs` 100 % / 94,67 %);
      `scripts/check.sh`, `scripts/coverage.sh`, `cargo deny check`,
      `scripts/perf-gate.sh` зелёные; новых зависимостей нет (`deps_crates`
      осталось 15).

**DoD**: выполнено; `mc-vfs::ops` и `mc-vfs-local::copy` покрыты unit- и
интеграционными тестами, быстрые пути и fallback измерены в criterion и
сравнены с `cp`/Java, baseline perf-gate обновлён; Linux- и
Windows-ветки платформенных вызовов написаны, но не проверены на этих ОС
(бэклог #53).

### 4.7 Фильтры — `done`

- [x] Новый крейт `mc-filter` (1 137 строк `src/lib.rs` с unit-тестами; 221
      строка golden-теста и 553 строки proptest): 37 классов
      `commons-file/filter` сведены к трейту `FileFilter` (`accept`/`reject`
      без инверсии, `matches` с инверсией, пакетные
      `filter_files`/`matches_all`/`accepts_all`/`rejects_all`) и предикатам:
      `StringFilter` по `Criterion::Name`/`Criterion::Path` с операциями
      `equals`/`starts_with`/`ends_with`/`contains`/`extension`/`regex`
      (`case_sensitive` и `inverted` задаются конструктором, невалидное
      выражение — `FilterError`), `AttributeFilter` (`FileAttribute`:
      Directory/File/Browsable/Archive/Symlink/Hidden/Root/System),
      `OperationFilter`, `SizeFilter`/`DateFilter` с `Comparison` (новые, в
      Java-оригинале их не было), `PassThroughFilter`; комбинаторы
      `AndFilter`/`OrFilter` (пустой список, как и в Java, принимает всё) и
      `NotFilter`; `ls(dir, filter)` заменяет `ls(FileFilter)`/
      `ls(FilenameFilter)`.
- [x] Golden-фикстура `docs/fixtures/filters/results.tsv` (28 кейсов на дереве
      `listing/tree.tsv`, снятая с Java-оригинала в 0.3) сверяется
      `crates/mc-filter/tests/filter_fixture.rs` по именам принятых файлов
      (включая path-фильтры с абсолютным путём `<ROOT>` и порядок
      `String.compareTo`).
- [x] Proptest `crates/mc-filter/tests/properties.rs` (8 свойств): строковые
      операции против наивных `==`/`starts_with`/`ends_with`/`contains`/
      списка расширений, regex-фильтр против наивной реализации на наборе
      шаблонов (включая `a|ab` и пустой шаблон), выбор `Name`/`Path`,
      `AttributeFilter`/`OperationFilter`/`SizeFilter`/`DateFilter` на моке с
      произвольными атрибутами, размером, датой и маской операций, комбинаторы
      `And`/`Or`/`Not` против булевой логики.
- [x] Расхождения и отложенное: Java-сеттеры (`setInverted`,
      `setCaseSensitive`, `setAttribute`, `setFileOperation`) и мутабельный
      `ChainedFileFilter` (`add`/`remove`/iterator) не портированы — фильтры
      неизменяемы после создания (бэклог #54); `FileSet`-перегрузки заменены
      срезом `&[FileHandle]`; Java-несогласованность `filter(C[])`/
      `filter(FileSet)`, игнорировавшая `inverted`, не воспроизведена;
      `Regexp*Filter` использует `regex` (полное совпадение `\A(?:…)\z`): нет
      обратных ссылок/lookaround Java, Unicode-регистр шире Java
      `CASE_INSENSITIVE`; `ls` фильтрует после `children()`, ранняя
      фильтрация по имени в `LocalFile` не перенесена (бэклог #55);
      пользовательского синтаксиса фильтров в оригинале нет.
- [x] Тесты: `mc-filter` 31 (22 unit + 1 fixture + 8 proptest); workspace
      940 → 971; покрытие `mc-filter` 100 % функций (103) / 100 % строк (634),
      workspace 100 % функций (2 858) / 99,20 % строк; `scripts/check.sh`,
      `scripts/coverage.sh`, `cargo deny check`, `scripts/perf-gate.sh`
      зелёные; normal-зависимостей 15 → 21 (`mc-filter` + `regex` и его
      `regex-automata`/`regex-syntax`/`aho-corasick`/`memchr`; внешний `regex`
      уже был в `Cargo.lock` dev-зависимостью criterion, лицензии
      MIT/Apache-2.0 разрешены), baseline обновлён.

**DoD**: выполнено; все 37 классов `commons-file/filter` покрыты предикатами
и комбинаторами, golden-фикстура 28/28 и proptest-свойства зелёные, покрытие
100 % функций, `check.sh`/`coverage.sh`/`deny`/`perf-gate.sh` чистые;
отложенные Java-API и расхождения regex зафиксированы в бэклоге (#54, #55).

### 4.8 Утилиты VFS — `done`

- [x] `mc-vfs/src/util/` (пакет `commons-file/util`): `path_utils` — свободные
      функции `remove_leading_separator`/`_with`, `remove_trailing_separator`/
      `_with`, `path_equals` (null-safe, нечувствительно к одному
      завершающему разделителю), Java-совместимый `get_path_hash_code`
      (`java_string_hash`), `remove_leading_fragments`, `get_depth`,
      `DestinationType`, `ResolvedDestination` и
      `resolve_destination`/`resolve_destination_with_parent` (относительный
      путь поверх базового каталога с наследованием credentials/properties,
      канонизация `.`/`..`/`~`, `EXISTING_FOLDER`/`EXISTING_FILE`/`NEW_FILE`,
      `None` при отсутствии родителя/базы); реестр схем передаётся явно.
- [x] `mc-vfs/src/util/path_tokenizer.rs` — `PathTokenizer` (прямой/обратный
      порядок, произвольные разделители, группировка подряд идущих
      разделителей в `last_separator`, `current_path`; `Iterator<Item =
      String>` вместо `Enumeration`, `next_filename() -> Option<String>`
      вместо `NoSuchElementException`).
- [x] `mc-vfs/src/util/file_comparator.rs` — `FileComparator` (`Criterion`:
      Name/Size/Date/Extension/Permissions/Owner/Group; `ascending`,
      `directories_first`, `Mode::Natural`/`Lexicographic`, `with_mode`,
      `with_name_func`, `sort`): каталоги первыми независимо от направления,
      размер каталога 0 и `-1` как максимум, `StringUtils.compareIgnoreCase` с
      `None < Some`; локаль/ICU `Collator` заменены `java_string_compare` и
      посимвольным Unicode-свёртыванием регистра — расхождение и возврат к
      collation в 11.2 зафиксированы в бэклоге #56.
- [x] `mc-vfs/src/util/file_set.rs` — `FileSet` (базовый каталог +
      `Vec<FileHandle>`, `new`/`from_file`/`base_folder`/`files`/`push`/`add_all`/
      `len`/`is_empty`, `Deref` на срез) и `windows_filename.rs` —
      `sanitize_windows_filename` (`WindowsFilenameSanitizer`: символы `<`,
      `>`, `:`, `"`, `/`, `\`, `|`, `?`, `*` и обратная кавычка → `_`).
      Подключение санитайзера к `LocalFile.getChild` на
      Windows отложено вместе с Windows-поддержкой (бэклог #58).
- [x] `mc-vfs/src/mime_types.rs` — `mime_type(FileHandle)` (`MimeTypes.
      getMimeType`): встроенная через `include_str!` таблица
      `crates/mc-vfs/resources/mime.types` (копия ресурса оригинала, 100
      строк), разбор `mime/type ext…` с перекрытием повторяющихся расширений,
      `None` для каталогов/без расширения/неизвестных; `mime_guess` и новые
      зависимости не понадобились.
- [x] `mc-vfs/src/mac_os_system_folder.rs` — `MacOsSystemFolder` (35 констант
      Java-перечисления с путями, `UserTrash`/`UserTemporaryItems` от
      переданного `home`, `suffix`/`path`/`is_in_user_home`), `is_system_file`,
      `is_system_path` (кэш путей для `HOME`/`USERPROFILE` в `OnceLock`,
      завершающий разделитель отбрасывается) и детерминированный
      `is_system_path_with_home`. `LocalFile::is_system` на macOS теперь
      вызывает `is_system_path` (на Windows по-прежнему `false` до
      `Kernel32`, бэклог #49); `LocalFile` также переведён на общий
      `path_utils::get_depth` вместо локальной копии.
- [x] `FileUtils.normalizeWithNFD` уже портирован в `mc-io` (этап 4.5);
      `CachedFile` — в 4.4 (`crates/mc-vfs/src/proxy.rs`). Не портированы
      осознанно: `util/FileMonitor` + `FileChangeListener` (в оригинале нет
      потребителей вне класса; слежение в порте — `mc-vfs::monitor` +
      `mc-sys-watch`), `Chmod` (внешний процесс; заменён
      `File::change_permissions`), `C`/`CLibrary` (JNA `statvfs`; заменён
      `mc-sys-fs::disk_space`), `Kernel32`/`Shell32`/`W32API` (Windows JNA —
      после MVP), `FilePool` (уже #41), `ResourceLoader` (classpath JVM; в
      Rust ресурсы встраиваются), `compat` (`CompatURLConnection`/
      `CompatURLStreamHandler` — адаптер `java.net.URL`; `getJavaNetURL` в
      Rust не нужен), `icon` (провайдеры/`IconCache` на Swing `Icon` —
      GUI-иконки в фазе 11 на `egui`). Причины сведены в бэклог #57.
- [x] Golden-фикстуры `docs/fixtures/util/` (6 файлов, сняты `Fixtures ...
      util` с `-Dos.name="Mac OS X" -Duser.home=/Users/fixture
      -Duser.language=en -Duser.country=US`; +469 строк Java-харнесса
      `Fixtures.java`/`gen-fixtures.sh`): `path_utils.tsv` (62 кейса),
      `path_tokenizer.tsv` (24), `mime_types.tsv` (13),
      `macos_system_folders.tsv` (35 enum-путей рефлексией + 13 проб),
      `comparator.tsv` (17 наборов критериев/режимов на 11 файлах),
      `resolve.tsv` (24 кейса `resolveDestination`). Потребители:
      `crates/mc-vfs/src/util/fixture_tests.rs` (5 тестов) и
      `crates/mc-vfs-local/tests/util_fixture.rs` (1 тест).
- [x] Расхождения: `FileComparator` без ICU-локали (бэклог #56);
      `remove_leading_fragments`/`get_depth` работают по `char`, а не по
      UTF-16 code units Java (для не-BMP символов возможно отличие);
      `is_system_file` не проверяет текущую ОС (проверку macOS делает
      `LocalFile::is_system`, как и в Java); `WindowsFilenameSanitizer` —
      только функция, без подключения к Windows-ветке `LocalFile.getChild`
      (#58); `MacOsSystemFolder` читает `HOME`/`USERPROFILE` вместо
      `user.home` JVM (на macOS значения совпадают).
- [x] Тесты: workspace 971 → 1 033 (+62); `mc-vfs` 237 unit/fixture-тестов (+61); покрытие `mc-vfs` 100 % функций (новые модули — 100 % функций,
      99–100 % строк), workspace 100 % функций (3 037) / 99,23 % строк
      (было 2 858 / 99,20 %); `scripts/check.sh` (`cargo fmt --check`,
      `clippy --workspace --all-targets -- -D warnings`, `cargo test
      --workspace`, `cargo deny check`) и `scripts/coverage.sh` зелёные;
      новых внешних и normal-зависимостей нет (ресурс `mime.types` встроен в
      крейт), горячие пути не менялись.

**DoD**: выполнено; утилиты путей/сортировки/`FileSet`/`MimeTypes`/
`MacOsSystemFolder` портированы и сверены с Java-оригиналом на golden-фикстурах
(`docs/fixtures/util/`, 6 файлов), `LocalFile::is_system` на macOS работает,
покрытие 100 % функций, `check.sh`/`coverage.sh`/`deny` чистые; отложенное и
расхождения зафиксированы в бэклоге (#56–#58).

### 4.9 Приёмка VFS — `done`

- [x] `mc-cli` (1 564 строки `src` + 220 строк интеграционных тестов): команды
      `ls [-l] [--stats] [PATH]`, `stat PATH`, `find PATH [--name S] [--ext .E]
      [--regex RE] [--type f|d|l] [-i] [--max-depth N]`, `cp [-r] [--stats] SRC
      DST`, `mv SRC DST`, `rm [-r] PATH...`, `--help`, `--version`; коды выхода
      0/1/2. `--stats` печатает `operation`, `elapsed_ms`, `peak_rss_kib` (и
      `entries`/`bytes`/`method`), этот вывод читает `scripts/perf-gate.sh`.
      Пути из argv передаются в `LocalFile::from_path` без разбора URL/`~`
      (shell уже раскрыл), операции `cp`/`mv`/`rm` отказывают на корень, `.` и
      `..`, `cp -r` пропускает ссылки с предупреждением и кодом 1, `mv` между
      томами не удаляет источник, если в дереве есть ссылки или не-UTF-8 имена.
      Тесты: 59 unit + 10 интеграционных (`crates/mc-cli/tests/cli.rs`).
- [x] Пакетные атрибуты листинга: в `mc-vfs` добавлены `FileStat`
      (`src/stat.rs`) и `File::children_with_stat` (по умолчанию опрашивает
      каждого ребёнка); `LocalFile` переопределяет метод через
      `mc-sys-fs::list_dir_attrs` — на macOS `getattrlistbulk(2)` пачками
      (имя/тип/размер/дата/права `ATTR_CMN_USERACCESS`, с дозапросом по пути
      для ссылок, точек монтирования, firmlink'ов и неполных записей), на
      остальных ОС — `read_dir` + `stat`/`access`. `LocalFile::from_path` и
      `canonicalize_local` (канонизация существующего префикса
      несуществующего пути, как в Java) используются CLI и проверкой
      «приёмник внутри источника». В `mc-vfs-local::copy` добавлены проверки
      пары «тот же inode»/FIFO и приёмника-ссылки для реф-линка; на macOS
      удалён `fcopyfile(3)` (`fcopyfile_data`, `CopyMethod::Fcopyfile`), см.
      замеры ниже.
- [x] Golden-фикстуры `docs/fixtures/ops/` (2 файла, сняты `Fixtures ... ops`
      с оригинала): `operations.tsv` (21 случай `AbstractFile.copyTo`/
      `moveTo`/`deleteRecursively` на дереве с каталогами, файлами и
      ссылками — статус `ok`/имя `FileTransferError`/`err` и снимок дерева) и
      `canonical_missing.tsv` (10 путей `getCanonicalPath`, включая
      несуществующие за ссылкой). Потребитель —
      `crates/mc-vfs-local/tests/ops_fixture.rs` (2 теста). Общий построитель
      дерева `listing/tree.tsv` вынесен в `mc-testkit::build_listing_tree`
      (используется `local_fixture.rs` и новыми тестами); `docs/fixtures/README.md`
      и `scripts/gen-fixtures.sh`/`Fixtures.java` обновлены.
- [x] Fuzz-цель `vfs_paths` (`fuzz/fuzz_targets/vfs_paths.rs`, зависимость
      `mc-vfs-local` в `fuzz/Cargo.toml`, `fuzz/.gitignore` для артефактов):
      путевые утилиты, `PathTokenizer`, `DefaultPathCanonizer`,
      `sanitize_windows_filename` и `LocalFile`. Первый прогон нашёл панику
      `remove_leading_fragments` на пустом разделителе (`"\n\n"` —
      `StringIndexOutOfBoundsException` в Java); исправлено
      (`path.get(position + 1..)`), добавлен unit-тест и повторный прогон.
      Финальные прогоны (cargo-fuzz): `file_url` 13 369 428 запусков (301 с),
      `vfs_paths` 14 324 628 (601 с), `xml_reader` 6 135 299 (61 с),
      `properties_reader` 1 765 623 (61 с) — падений нет.
- [x] Замеры из `BUDGETS.md` (внутренний APFS SSD, release-бинарь, фикстуры
      0.2): листинг 10 000 файлов с атрибутами — `children_with_stat`
      **7,48 мс** (criterion) и **9,88 мс** (`mc ls --stats`, медиана 5
      прогретых запусков) против Java 286,5 мс, бюджет ≤ 40 мс выполнен;
      копирование 1 GiB — `CopyStrategy::Auto` (реф-линк) **0,185 мс**
      (criterion; `mc cp --stats` 0,34 мс, процесс 2,1 мс); `Buffered`
      **669,1 мс** в criterion (устойчивый режим: прогрев 3 с и 10 копий
      подряд), на коротком прогоне release-примера — 374–447 мс против Java
      `Bench copy` 373–436 мс (медиана 20 прогонов 433 мс), то есть паритет;
      `/bin/cp` в тот же момент — 1,39 с (в 4.6 было ≈0,53 с). Бюджет ≥ 90 %
      скорости `cp` выполнен; 10 000 мелких файлов — `Auto` 611,5 мс,
      `Buffered` 582,8 мс.
      Новые бенчи `list_dir_10k_with_stat` и `list_dir_10k_stat_per_file`
      добавлены в `benches/listing.rs`, baseline обновлён, `perf-gate.sh` PASS;
      числа и методика — в `docs/perf/BUDGETS.md`.
- [x] Тесты: workspace 1 033 → 1 106 (+73; `mc-cli` 69, `mc-sys-fs` 30,
      `mc-vfs` 270, `mc-vfs-local` 130); покрытие workspace 100 % функций
      (3 243 из 3 243) / 99,21 % строк; `scripts/check.sh` (`fmt`, `clippy
      --workspace --all-targets -- -D warnings`, `test`, `deny`),
      `scripts/coverage.sh` и `scripts/perf-gate.sh` зелёные; новых внешних
      зависимостей нет (`deps_crates` 21, `mc-cli` использует workspace-крейты
      `mc-vfs`/`mc-vfs-local`/`mc-filter`).
- [x] Отложено/расхождения (бэклог #59–#60): пакетный листинг с атрибутами
      ускорен только на macOS, на Linux/Windows остаётся поштучный опрос;
      `mc-cli` отклоняет пути не в UTF-8 (ограничение строкового `FileUrl`).

**DoD**: выполнено; CLI-харнесс, сверка с Java-оригиналом на фикстурах
(`docs/fixtures/ops/`, плюс существующие `listing`/`local`/`util`), замеры
листинга 10k и копирования 1 GiB в пределах целей R1, финальный fuzz URL/путей
чистый, покрытие 100 % функций, `check.sh`/`coverage.sh`/`deny`/`perf-gate.sh`
зелёные; фаза 4 закрыта (9 этапов из 9).

---

## Фаза 5. Форматы архивов (5 этапов)

Java: 11 311 (`format-*` 10 229 + `archiver` 1 082) → Rust ≈ 16 966 → 5 этапов.

| Этап | Содержание | Java-источник | Статус |
|---|---|---|---|
| 5.1 | `mc-archive`: абстракция архива, записи, реестр форматов, открытие/закрытие, лимиты распаковки | `mucommander-archiver/src/main/java/com/mucommander/commons/file/archiver/*`, `mucommander-commons-file/src/main/java/com/mucommander/commons/file/archive/*` | done |
| 5.2 | zip + tar + gzip/bzip2/xz через крейты + сверка с Java-оригиналом | `format-zip` (6 380), `format-tar`, `format-gzip`, `format-bzip2`, `format-xz` | todo |
| 5.3 | Свой код: iso | `format-iso` (1 112) | todo |
| 5.4 | Свой код: ar, cpio, rpm, lst | `format-ar`, `format-cpio`, `format-rpm`, `format-lst` | todo |
| 5.5 | 7z и rar через крейты + фикстуры | `format-sevenzip`, `format-rar` | todo |

### 5.1 `mc-archive` — `done`

- Абстракция: `Archive` (список записей, чтение записи потоком, распаковка/упаковка),
  без чтения архива целиком.
- Защита от zip-slip и бомб (лимиты по размеру/числу записей/глубине), тесты на атаки.
- [x] Создан крейт `mc-archive` (4 601 строка Rust с тестами: `src` 4 503 +
      `tests/properties.rs` 98; normal-зависимости — workspace-крейты `mc-vfs`
      и `mc-io`, новых внешних нет):
  - `format`: `ArchiverFormat` (8 форматов `Archiver`: `java_id`/`from_java_id`,
        `name`, `extension`, `supports_many_entries`, `supports_comment`,
        `supports_password`, `single_entry_formats`/`many_entries_formats`),
        `normalize_entry_path` (`\` → `/`, `/` у каталога), `check_password`
        (`UnsupportedPassword` для не-Zip);
  - `entry`/`tree`: `ArchiveEntry` (путь, имя, глубина, дата, размер, exists,
        права по умолчанию `0644`/`0755` или явные, владелец, группа, симлинк,
        цель ссылки; равенство и хеш без учёта завершающего `/`) и
        `ArchiveEntryTree` (автосоздание промежуточных каталогов, замена
        каталога, отдельные листья для дубликатов файлов, как в Java);
  - `iterator`: `ArchiveEntryIterator` (`next_entry`/`close`),
        `SingleArchiveEntryIterator`, `WrapperArchiveEntryIterator<I>`;
  - `archive`: `Archive` (`entries()` — ленивый итератор, `open_entry()` —
        поток содержимого без чтения архива целиком), `OpenOptions` (пароль),
        `ArchiveFormatProvider` (имя, расширения, `open`), `ArchiveRegistry`
        (регистрация/замена/удаление, первое совпадение расширения без учёта
        регистра, `open`/`wrap_archive`/`is_archive_filename`, реализация
        `mc_vfs::ArchiveResolver`);
  - `writer`: `ArchiveWriter` (`format`, `format_name`, `supports_*`,
        `set_comment`, `create_entry`, `close`), `SingleFileArchiveWriter`
        (`SingleFileArchiver`: одна запись, повторная — `MultipleEntries`),
        `write_archive_entry` (нормализация пути, 64 КиБ буфер);
  - `limits`/`extract`: `ArchiveLimits` (по умолчанию 100 000 записей, 64 ГиБ
        запись, 256 ГиБ сумма, глубина 64), `sanitize_entry_path` (отклоняет
        пустой/абсолютный путь, `..`, префикс диска Windows, NUL; нормализует
        `\`/`.`, добавляет `/` каталогу), `ExtractionGuard` (проверка записи и
        фактически прочитанных байт — декларированный размер может врать),
        `copy_entry_limited`, `validate_symlink_target`, `extract_archive`
        (потоковая распаковка, защита от выхода пути/ссылки наружу, отказ
        писать через существующую/созданную ссылку, удаление частичного файла
        при ошибке);
  - `vfs`: `ArchiveFile`/`ArchiveEntryFile` — read-only VFS-обёртки (аналог
        `AbstractArchiveFile`/`AbstractROArchiveEntryFile`): делегирование
        нижележащему файлу, ленивое дерево записей с кэшем по дате,
        `is_archive`, `ls`/чтение записей, `parent_archive`, `resolve_url`
        для путей архива и записей.
- [x] Интеграция `mc-vfs`: добавлены `File::parent_archive` (по умолчанию
      `None`) и `FileHandle::parent_archive` (обход цепочки прокси), реализация
      в `ProxyFile`/`CachedFile`; `ArchiveResolver` и
      `SchemeRegistry::set_archive_resolver`/`archive_resolver`, разбор пути по
      `PathTokenizer` с оборачиванием архивных сегментов и записей (закрыты
      бэклог #38, #42, #45; кэш промежуточных файлов не портирован — #41).
- [x] Golden-фикстуры `docs/fixtures/archives/` (+5 файлов, сняты `Fixtures ...
      archive`): `formats.tsv` (8 форматов), `normalize.tsv` (6 кейсов),
      `entries.tsv` (7 записей `ArchiveEntry`), `tree_nodes.tsv` (9 узлов
      дерева) и `tree_find.tsv` (14 проб); потребитель —
      `crates/mc-archive/src/fixture_tests.rs` (5 тестов). Обновлены
      `scripts/gen-fixtures.sh`, `Fixtures.java` и `docs/fixtures/README.md`.
- [x] Тесты и защита: 76 unit + 5 proptest-свойств (`sanitize_entry_path`,
      `validate_symlink_target`) + тесты атак (zip-slip, абсолютные пути,
      префиксы дисков, NUL, глубина, число записей, бомба с лживым размером,
      суммарный размер, ссылка наружу, запись через созданную/существующую
      ссылку); fuzz-цель `archive_paths` (`cargo-fuzz`, 1 032 966 запусков за
      21 с, падений нет). `mc-vfs` +2 теста на оборачивание/`parent_archive`.
      Покрытие workspace 100 % функций (3 628) / 99,22 % строк; `mc-archive` —
      100 % функций (366) / 99,50 % строк; `scripts/check.sh`,
      `scripts/coverage.sh`, `cargo deny check` зелёные.
- [x] Отложено/расхождения (бэклог #61–#65): запись/изменение содержимого
      архивов (`AbstractRWArchiveFile`, `RWArchiveEntryFile`) — в 5.2 с zip;
      `extract_archive` пока не применяет права/дату записей (и на Windows
      создаёт только файловые symlink); `wrap_archive` оборачивает только
      существующий обычный файл (не ленивая обёртка для несуществующего/
      каталога), `resolve_canonical` архивных файлов возвращает тот же
      архив/запись; `ArchiveEntry::name("")` возвращает `""` вместо исключения
      Java; встроенные провайдеры форматов появятся в 5.2.

**DoD**: выполнено; абстракция архива/записей, реестр форматов, открытие и
упаковка/распаковка с лимитами и защитой от атак реализованы и сверены с
Java-оригиналом на golden-фикстурах (`docs/fixtures/archives/`, 5 файлов),
fuzz-цель чистая, покрытие 100 % функций, `check.sh`/`coverage.sh`/`deny`
зелёные; отложенное и расхождения зафиксированы в бэклоге (#61–#65).

### 5.2 zip/tar/gzip/bzip2/xz — `todo`

- Свой zip-модуль (6 380 строк Java) не переносим — берём `zip`; проверяем поведение
  оригинала: имена в кодировках, `zip://`-навигация, обновление архива (если есть),
  симлинки, пароли (если поддерживались — учесть).
- Кодировки имён в zip — важная точка тестов (`cp866`/`cp437`, BOM-флаги).

### 5.3 iso — `todo`

- ISO9660 + Joliet/Rock Ridge; fuzz парсера; фикстуры из оригинала; ISO-образы с большими
  файлами (multi-extent).

### 5.4 ar/cpio/rpm/lst — `todo`

- Свой код на `nom` или ручной разбор; fuzz каждого парсера; фикстуры из оригинала.

### 5.5 7z/rar — `todo`

- `sevenz-rust` и `unrar`; проверить многотомные архивы и пароли; bzip2-в-7z и т. п.;
  если крейт не покрывает поведение — зафиксировать ограничение в `docs/STAGES.md`
  (бэклог) и не молчать.

---

## Фаза 6. Базовые протоколы (5 этапов)

Java: 11 733 → Rust ≈ 17 600 → 5 этапов.

| Этап | Содержание | Java-источник | Статус |
|---|---|---|---|
| 6.1 | Каркас протоколов: `FileSystemProvider`, пул соединений, пул креденшелов, таймауты, мок-серверы | `protocol-api`, `commons-file/…/connection/*`, `Auth*` | todo |
| 6.2 | FTP + HTTP | `protocol-ftp` (1 908), `protocol-http` (1 188) | todo |
| 6.3 | SFTP | `protocol-sftp` (1 398) | todo |
| 6.4 | S3 + GCS | `protocol-s3` (1 827), `protocol-gcs` (1 835) | todo |
| 6.5 | Dropbox + OneDrive + Google Drive | `protocol-dropbox` (926), `protocol-onedrive` (1 104), `protocol-gdrive` (1 547) | todo |

Требования к каждому протоколу: синхронное ядро (операции идут через `mc-job`), пул
соединений с ограничением, ретраи только на идемпотентных операциях, креденшелы не логируются,
тесты против мок-сервера, приёмка — замер скорости против Java-оригинала (или против
эталонного CLI).

## Фаза 7. Тяжёлые протоколы (13 этапов)

Java: 33 815 (33 224 `protocol-*` + `sun-net-www` 1 543 + `bonjour` 591) → Rust ≈ 50 722 → 13 этапов.

| Этап | Содержание | Java-источник | Статус |
|---|---|---|---|
| 7.1 | SMB: исследование, выбор крейта, протокол-минимум (листинг, чтение, запись, переименование, удаление) | `protocol-smb` (2 191), `jcifs`/`smbj` | todo |
| 7.2 | SMB: атрибуты, права, блокировки, таймауты, ошибки, большие файлы | `protocol-smb` | todo |
| 7.3 | SMB: мок-сервер/интеграционные тесты, приёмка | `protocol-smb` | todo |
| 7.4 | NFS: RPC/XDR, portmap/mount, `sun-net-www`-замена | `protocol-nfs` (22 762), `sun-net-www` (1 543) | todo |
| 7.5 | NFS: NFSv3 операции (getattr, lookup, read, write, create, remove, rename, mkdir, rmdir) | `protocol-nfs` | todo |
| 7.6 | NFS: атрибуты, права, симлинки, кэширование, большие файлы | `protocol-nfs` | todo |
| 7.7 | NFS: интеграция, тесты, приёмка | `protocol-nfs` | todo |
| 7.8 | vSphere + oVirt | `protocol-vsphere` (1 956), `protocol-ovirt` (1 528) | todo |
| 7.9 | ADB + registry | `protocol-adb` (1 162), `protocol-registry` (1 045) | todo |
| 7.10 | Hadoop | `protocol-hadoop` (1 037) | todo |
| 7.11 | Bonjour/mDNS | `bonjour` (591) | todo |
| 7.12 | Приёмка фазы: сводный прогон, замеры, документация ограничений | — | todo |
| 7.13 | Резерв (риски: SMB/NFS могут занять больше) | — | todo |

> Оценка фазы 7 — самая неопределённая: SMB- и NFS-клиенты в Rust менее зрелые, чем
> Java-библиотеки. Перед этапом 7.1 — отдельное исследование (в его рамках можно решить
> оставить только NFSv3 и минимальный SMB2/3).

## Фаза 8. Сервисы и ядро без UI (9 этапов)

Java: 22 756 (`core` без `ui` 18 015 + `command` 2 360 + `process` 1 131 + `translator` 402 +
`encoding` 702 + `core-preload` 146) → Rust ≈ 34 134 → 9 этапов.

`archiver` учтён в фазе 5, `bonjour` — в фазе 7.

| Этап | Содержание | Java-источник | Статус |
|---|---|---|---|
| 8.1 | `mc-command`: реестр команд, исполнитель, контекст | `mucommander-command` (2 360) | todo |
| 8.2 | `mc-process`: запуск внешних процессов, отмена, лимиты, env | `mucommander-process` (1 131) | todo |
| 8.3 | `mc-translator` + `mc-encoding`: словари (30 `dictionary_*.properties`), кодировки имён | `mucommander-translator` (402), `mucommander-encoding` (702) | todo |
| 8.4 | `mc-job` ядро: `FileJob`, `JobsManager`, состояния, отмена, прогресс | `core/job/*` (6 608) | todo |
| 8.5 | `mc-job` реализация: коллизии имён, рекурсивные копирование/перемещение/удаление, лимиты | `core/job/impl/*` | todo |
| 8.6 | `mc-core`: смена каталога, история, монитор изменений, `LocationChanger`, `ChangeFolderThread` | `core/*` (3 340) | todo |
| 8.7 | `mc-bookmark` + `mc-auth` | `core/bookmark/*` (1 808), `core/auth/*` (957) | todo |
| 8.8 | `mc-search` + `mc-snapshot` | `core/search/*` (1 155), `core/snapshot/*` (837) | todo |
| 8.9 | `mc-text`, `core/utils`, `core/module` (без плагинов) + связка `mc-cli` и приёмка фазы | `core/text/*` (516), `core/utils/*`, `core/module/*` | todo |

## Фаза 9. Просмотрщики (4 этапа)

Java: 8 242 → Rust ≈ 12 400 → 4 этапа.

| Этап | Содержание | Java-источник | Статус |
|---|---|---|---|
| 9.1 | `mc-viewer-text`: текст, кодировки (связка с `mc-encoding`), большие файлы (mmap/окна) | `viewer-text` (2 230) | todo |
| 9.2 | `mc-viewer-binary`: hex-вид, поиск, смещения | `viewer-binary` (4 431) | todo |
| 9.3 | `mc-viewer-image`: декодирование и масштабирование | `viewer-image` (1 173) | todo |
| 9.4 | `mc-viewer-pdf`: выбор движка (pdfium/`pdf`), ограничения, тесты | `viewer-pdf` (408) | todo |

## Фаза 10. Интеграция с ОС (3 этапа)

Java: 6 947 → Rust ≈ 10 400 → 3 этапа.

| Этап | Содержание | Java-источник | Статус |
|---|---|---|---|
| 10.1 | Linux/Unix: рабочая папка, корзина (freedesktop trash), .desktop, определение ПК | `os-linux` (2 421) | todo |
| 10.2 | macOS: NSWorkspace/корзина/ассоциации файлов, тема ОС, меню | `os-macos` (2 382), `os-macos-java8` (1 476) | todo |
| 10.3 | Windows: диски, корзина, атрибуты, shell-ассоциации | `os-win` (583) | todo |

## Фаза 11. GUI (28 этапов)

Java: 74 023 (Swing) → Rust ≈ 111 000 → **28 этапов** (верхняя оценка; immediate-mode GUI на
egui обычно в 1,5–2 раза компактнее Swing, поэтому 14–20 этапов — реалистичный диапазон,
уточнить после этапов 11.1–11.3). Детальная нарезка фиксируется перед этапом 11.1; ниже —
рабочий список этапов, привязанный к фактическим подпакетам `mucommander-core/…/ui`.

| Этап | Содержание | Java-ориентир | Статус |
|---|---|---|---|
| 11.1 | Каркас приложения: окно, две панели, сплиттер, статус-бар, вкладки | `ui/main/*` (16 792), `ui/tabs/*` (1 198) | todo |
| 11.2 | Файловая таблица: колонки, сортировка, рендер, виртуализация | `ui/table/*` (384), `ui/list/*` (654) | todo |
| 11.3 | Иконный/списочный вид, шрифты, размеры | `ui/icon/*` (1 678) | todo |
| 11.4 | Адресная строка, история, кнопки навигации | `ui/main/*`, `core/LocalLocationHistory` | todo |
| 11.5 | Быстрый поиск и автодополнение | `ui/quicksearch/*` (399), `ui/autocomplete/*` (2 049) | todo |
| 11.6 | Реестр действий UI, команды, контекстное меню | `ui/action/*` (16 182) | todo |
| 11.7 | Горячие клавиши, меню, конфликты клавиш | `ui/action/*`, `ui/event/*` (406) | todo |
| 11.8 | Кнопки и панели инструментов | `ui/button/*` (903) | todo |
| 11.9 | Темы и оформление: палитры, шрифты, стили, тёмная/светлая | `ui/theme/*` (5 606), `ui/laf/*` (461) | todo |
| 11.10 | Drag-and-drop между панелями и извне | `ui/dnd/*` (1 117) | todo |
| 11.11 | Быстрый список папок (quicklist) | `ui/quicklist/*` (1 243) | todo |
| 11.12 | Диалог файловых операций: копирование/перемещение/удаление/переименование | `ui/dialog/file/*` | todo |
| 11.13 | Диалог свойств: атрибуты, права, размер, расположение | `ui/dialog/file/*` | todo |
| 11.14 | Диалог упаковки/распаковки архивов | `ui/dialog/file/*`, `archiver` | todo |
| 11.15 | Диалог поиска | `ui/dialog/file/*`, `ui/search/*` | todo |
| 11.16 | Диалог настроек и кастомизации | `ui/dialog/pref/*`, `ui/dialog/customization/*` | todo |
| 11.17 | Диалог закладок | `ui/dialog/bookmark/*` | todo |
| 11.18 | Диалог аутентификации и работы с креденшелами | `ui/dialog/auth/*` | todo |
| 11.19 | Диалог подключения к серверу | `ui/dialog/server/*` | todo |
| 11.20 | Диалоги вкладок, старта и завершения | `ui/dialog/tab/*`, `ui/dialog/startup/*`, `ui/dialog/shutdown/*` | todo |
| 11.21 | «О программе», справка, отчёты об ошибках | `ui/dialog/about/*`, `ui/dialog/help/*`, `ui/dialog/debug/*` | todo |
| 11.22 | Прогресс и уведомления | `ui/progress/*` (96), `ui/notifier/*` (649) | todo |
| 11.23 | Встроенные просмотрщики в окне | `ui/viewer/*` (1 519) | todo |
| 11.24 | Выбор файлов и каталогов | `ui/chooser/*` (1 699) | todo |
| 11.25 | Текстовые поля, комбобоксы, попапы | `ui/text/*` (393), `ui/combobox/*` (138), `ui/popup/*` (65) | todo |
| 11.26 | Терминал (вне v1; отдельным решением) | `ui/terminal/*` (732), `jediterm` | todo |
| 11.27 | Интеграция с ОС: иконки, тёмная тема, меню macOS | `ui/laf/*`, `ui/theme/*`, `os-*` | todo |
| 11.28 | Приёмка GUI: сценарии, отзывчивость (≤16 мс), клавиатурная доступность, замеры памяти | — | todo |

## Фаза 12. Сборка, упаковка, миграция, приёмка (2 этапа)

| Этап | Содержание | Java-ориентир | Статус |
|---|---|---|---|
| 12.1 | Сборка и упаковка: релизные профили, macOS `.app`/DMG, Linux tar/AppImage, Windows zip; воспроизводимая сборка | `package/` (osx/unix/windows), `build.gradle` (launch4j, macAppBundle) | todo |
| 12.2 | Миграция настроек и закладок из Java-версии, финальная приёмка по всем бюджетам `BUDGETS.md` | `mucommander-preferences`, `core/bookmark` | todo |

---

## Минимальный вертикальный срез (MVP)

Если полный паритет не нужен — обязательный минимум, дающий работающий файловый менеджер
для локальных файлов и архивов:

**Фазы 0, 1, 2, 3, 4, 5 → 8 (этапы 8.1–8.6, 8.9) → 10.1–10.2 → 11 (этапы 11.1–11.15,
11.22–11.24) → 12.**

Даёт: локальная ФС, архивы (zip/tar/iso…), поиск, копирование с прогрессом, темы,
диалоги операций, настройки. Откладывается: сетевые протоколы, просмотрщики (кроме
текста), Windows, терминал, плагины. Оценка MVP: 4+2+3+3+9+5+6+1+2+15+3+2 = **55 этапов**
≈ 55 млн токенов.

## Журнал

- **0.1 Каркас workspace** (2026-12-28). Workspace, toolchain 1.101.0, lints (pedantic+nursery,
  `unwrap_used`/`expect_used`/`todo`/`unimplemented`), профиль release, `deny.toml`, `COPYING`
  (622 строки GPL-3.0), `.cargo/config.toml`, `scripts/check.sh`, smoke-крейт `mc-util` (1 метод, 2 теста).
  `check.sh` зелёный; покрытие `mc-util` 100 % функций / 100 % строк (3 функции, 11 строк); 0 зависимостей.
- Удивило: `#![forbid(unsafe_code)]` продублирован в `Cargo.toml` и в либе (лint workspace не влияет
  на сам `forbid`-атрибут); `non_snake_case` конфликтует с R3-конвенцией имён тестов — нужен
  `#![cfg_attr(test, allow(non_snake_case))]` в каждом крейте. Канал `stable` в `rust-toolchain.toml`
  тянет автообновление тулчейна, поэтому закреплена версия `1.101.0`.

- **0.2 Базовые замеры Java-оригинала** (2026-12-28). Оригинал 1.6.3 (`cb3d4df`, Gradle 9.9.3,
  OpenJDK 25.0.2) собран из исходников; добавлены `scripts/bench-java.sh`,
  `scripts/bench-java/Bench.java`, `docs/perf/BUDGETS.md`. Замеры на Apple M4 / macOS 27.3:
  старт до UI 906 мс (медиана 5), RSS 312,9 МиБ; листинг 10 000 файлов `ls()` 12,7 мс,
  `ls()`+атрибуты 286,5 мс; копирование 1 GiB 436,4 мс (2346 МиБ/с); zip 10 000 entries
  19,8 мс.
- Удивило: `-v` под `runJpms` падает (JarFile открывает каталог классов) — для генерации
  args.txt без GUI пришлось взять `-h`; при смене JDK Gradle-сборка оригинала ломается на
  старом `module-info.class` в каталоге классов (скрипт делает `gradle clean` по метке JDK);
  потоковое копирование Java (64 КиБ) на этой машине быстрее `cp` (~1,4–1,6 с против 436 мс).

- **0.3 Тестовая инфраструктура и фикстуры** (2026-12-28). Добавлены `mc-testkit` (0 зависимостей),
  `scripts/gen-fixtures.sh` + Java-харнесс (618 строк), фикстуры в `docs/fixtures/`:
  `listing` (14 входных записей → 13 строк листинга), `filters` (28 кейсов), `canonizer`
  (21 кейс), `archives` (zip/tar + извлечённые записи), `localization` (en/ru/de, 986/991/988
  строк словарей + форматные кейсы), `README.md`, `scripts/coverage.sh`, `docs/waivers.md`.
  Пример-тест `crates/mc-util/tests/listing_fixture.rs` строит дерево через `std::fs` и
  сверяет `listing.tsv` побайтово; `scripts/coverage.sh` даёт 100 % функций / 100 % строк
  (13 функций, 66 строк). `check.sh` и `cargo deny check` зелёные.
- Удивило: на Unix `LocalFilePermissions` отдаёт только user-биты (маска `0700`), поэтому
  `getPermissionsString()` — 4 символа (`-rw-`, `drwx`, `lrwx`, `----`); файл с режимом `0000`
  не даёт выставить mtime после chmod (генератор ставит время до смены прав); zip-записи без
  POSIX-атрибутов получают дефолтные `0644`/`0755`, а tar сохраняет режимы из спецификации;
  `LocalFile.getAbsolutePath()` добавляет `/` для каталогов, из-за чего path-фильтр по
  `<ROOT>/sub` без нормализации не срабатывал.

- **0.4 Бенч-харнесс и perf-gate** (2026-12-28). Добавлены `mc-cli` (бинарь `mc`:
  `--help`/`--version`/`--stats [PATH]`), `mc-sys-proc` (`libc 0.2`, `getrusage` → пиковая
  RSS; workspace-линт `unsafe_code` ослаблен `forbid → deny`, в остальных крейтах
  по-прежнему `#![forbid]`), `criterion 0.7` (dev-only, только `cargo_bench_support`) +
  smoke-бенч `mc_util/non_blank`, `scripts/perf-gate.sh`, `docs/perf/baseline.tsv`,
  `docs/perf/report.md`, пороги в `docs/perf/BUDGETS.md`. Замеры smoke-бинаря
  (M4/macOS 27.3): старт 1,17 мс (hyperfine, 200 запусков), бинарь 319 360 Б,
  RSS 1 584 КиБ, бенч ≈ 4,8 мкс, normal-зависимостей 5 (лимит 40). `check.sh`,
  `coverage.sh` (100 % функций / 99,63 % строк, 43 функции), `cargo deny check`,
  `perf-gate.sh` — зелёные.
- Удивило: `brew install hyperfine` в этой среде падает (Homebrew на внешнем диске
  заблокирован песочницей) — `hyperfine 2.0.0` поставлен `cargo install hyperfine --locked`;
  у hyperfine 2.0 новый JSON schema v2 (`results[0].summary.time_wall_clock.median`), а 20
  запусков на старте дают разброс до ~20 % — для порога 5 % взято 200 запусков; BSD `awk`
  печатает дробные числа с локальной запятой — в `perf-gate.sh` экспортирован `LC_ALL=C`;
  workspace-линт `unsafe_code = "forbid"` не позволяет точечный `allow` в `mc-sys-*` (Cargo
  не даёт переопределять lint в члене workspace), поэтому в `[workspace.lints]` теперь `deny`, а
  `#![forbid(unsafe_code)]` остаётся в каждом обычном крейте; `cargo tree -e normal`
  выводит пустую строку и дубли `(*)`, поэтому счётчик зависимостей нормализуется
  `sed`/`grep` перед `sort -u`.

- **1.1 `mc-util`** (2026-12-28). Реализованы `string` (`ends_with_ignore_case`,
  `starts_with_ignore_case`, `equals`, `parse_int_def`, `capitalize`, `flatten`,
  `is_null_or_empty`, `bytes_to_hex_str`), `collections::Pair`, `error::BufferOverflowException`,
  `locale::normalize_language_tag`, `xml::{XmlAttributes, XmlWriter, escape}` (вывод побайтово как в
  Java: декларация UTF-8, отступ 4, escaping `& " ' < >`), `cache::LruCache` (LRU + TTL,
  истёкшие чистятся до вытеснения, время явное) и `circular_buffer` (`CircularByteBuffer` +
  `Reader`/`Writer`: `Mutex`+`Condvar`, blocking/non-blocking, `infinite` с resize, `mark`/`reset`,
  `skip`, `close`/`Drop`, overflow как `io::Error` с `downcast`). 2 308 строк Rust (включая тесты),
  84 unit-теста + 11 doctests + интеграционный `listing_fixture` + proptest (96 кейсов против
  наивной модели `VecDeque`), покрытие `mc-util` 100 % функций (191) / 100 % строк,
  workspace-гейт 100 % функций / 99,94 % строк; `check.sh` и `cargo deny` зелёные;
  новых normal-зависимостей нет (`proptest 1.11` — dev-only,
  `default-features = false, features = ["std"]`).
- Удивило: в Java `FastLRUCache.get()` после `purgeExpiredItems()` всё равно отдельно проверяет
  срок записи (нужно из-за 1-секундной задержки purge) — в Rust без задержки проверка стала
  недостижимой и убрана; в `CircularByteBuffer.write()` оригинал ограничивает перенос записи
  `buffer.length - markPosition - 1` вместо `markPosition - 1`, из-за чего при активной метке
  возможна лишняя блокировка на 100 мс — в порте запись заполняет всё свободное место за один
  проход; `println` в Java `PrintWriter` зависит от платформы (`\r\n` на Windows) — в порте
  всегда `\n`; cargo-llvm-cov считает каждую мономорфизацию generic-функции и её closure,
  поэтому тесты LRU-кэша пришлось свести к одной паре типов, иначе «лишние» инстанцирования
  с нулевыми счётчиками валили 100 % функций.

- **1.2 `mc-runtime`** (2026-12-28). Добавлен крейт `mc-runtime` (967 строк вместе с
  тестами): `Os` (`parse`/`current`/`is_unix_based`), `Version` и `OsVersion` (числовое
  сравнение, именованные константы macOS/Windows, `is_current_*` как у
  `ComparableRuntimeProperty`, кэш `OnceLock`), `Arch` + `RuntimeInfo` вместо
  JVM-зависимого `JavaVersion`, опрос версии ОС через `sw_vers`/`uname`/`/proc`/`cmd ver`.
  42 unit-теста + 3 proptest-свойства; покрытие `mc-runtime` 100 % функций / 98,79 %
  строк, workspace 100 % функций / 99,81 %; `check.sh`, `coverage.sh`, `cargo deny check`
  зелёные; normal-зависимостей не добавлено.
- Удивило: `cargo-llvm-cov` считает запасные платформенные функции и closures: тест
  `current()` на macOS не заходил в `uname`-fallback, и функция `uname_release` оставалась
  с 0 вызовов — пришлось покрыть её отдельным тестом; `Version::parse` с переполнением
  `minor`/`patch` молча давал 0 (исправлено на `None`); на этой машине JVM `os.version`
  и `sw_vers -productVersion` совпадают (`27.3`), но в общем случае `uname -r` на macOS —
  версия ядра Darwin, поэтому основной источник — `sw_vers`, а `uname` только запасной.

- **2.1 `mc-conf` модель** (2026-12-28). Добавлен крейт `mc-conf` (1 986 строк
  `src` вместе с unit-тестами + 264 строки интеграционного `conf_fixture` = 2 250):
  `Configuration` (`Mutex`-дерево, `Send + Sync`, типизированный доступ, `get_or_set_*`),
  `ConfigurationSection` (`BTreeMap`, prune пустых ветвей), `ValueList`/`ValueIterator`
  (семантика `StringTokenizer`), `ConfError`, `ConfigurationEvent` + `subscribe()`
  (ограниченный канал 64, неблокирующий `try_send`). Java-совместимый разбор чисел
  (trim/suffix/`NaN`/`Infinity`); форматирование float — round-trip `Debug` с
  `NaN`/`Infinity`. Добавлены golden-фикстуры `docs/fixtures/conf/{values,operations}.tsv`
  (65 + 54 строки) через новый режим `conf` в `scripts/gen-fixtures.sh`; Rust-тест
  `crates/mc-conf/tests/conf_fixture.rs` сверяет их побайтово. 97 unit-тестов + 1 proptest
  + 2 fixture-теста; покрытие `mc-conf` 100 % функций (225) / 99,91 % строк, workspace
  100 % функций / 99,85 % строк; `check.sh`, `coverage.sh`, `cargo deny check` зелёные;
  normal-зависимостей не добавлено (workspace-счётчик `cargo tree` теперь 7:
  mc-runtime и mc-conf добавились после baseline 0.4, бюджет ≤ 40).
- Удивило: Java `StringTokenizer` с пустым разделителем отдаёт всю непустую строку одним
  токеном, а `Configuration.moveToParent` при имени без сегментов (`.`, `..`, пустое)
  сохраняет исходное имя целиком как имя переменной корня — оба края воспроизведены
  golden-фикстурами; `Configuration.setVariable` с пустой строкой удаляет переменную, но
  НЕ подчищает опустевшие секции (в отличие от `removeVariable`) и шлёт событие с пустым
  значением; `getVariable(name, "")` для отсутствующей переменной шлёт событие, ничего не
  записав; `Float.parseFloat` в Java принимает пробелы по краям, суффиксы `f/d/F/D` и
  `Infinity`/`NaN` (но не `NaNf`), а Rust `str::parse` — `inf`/`nan` в любом регистре,
  поэтому пришлось сделать свой разбор поверх `parse`; в `cargo-llvm-cov` closures на
  недостижимых ветках (`map_err(|_| ...)`) считаются непокрытыми функциями — защитные
  ветки ошибок записаны через `let ... else`/`match`, чтобы держать 100 % функций; в
  первой версии golden-фикстуры `float_parse_space` (« 1.5») вскрыл расхождение парсинга
  пробелов и был исправлен в порте.

- **2.2 `mc-conf` I/O** (2026-12-28). Добавлены `xml.rs` (свой XML-парсер и
  `XmlConfigurationWriter`), `io.rs` (`ConfIoError`, `ConfigurationBuilder`,
  `DefaultConfigurationBuilder`, `ConfigurationReader`, `ConfigurationSource`,
  `FileConfigurationSource`, loader и методы `Configuration::read*/write*` с
  удержанием блокировки на весь разбор), `properties.rs` (`PropertiesReader`/`Writer`
  по семантике `java.util.Properties`), golden-фикстуры `conf/xml/*.xml`,
  `conf/xml_reader.tsv` (37), `conf/properties_reader.tsv` (32),
  `conf/properties_writer.tsv` (9), `tests/io_fixture.rs`, `tests/fuzz_robustness.rs`,
  цели `fuzz/` (`cargo-fuzz`). Тесты: 159 lib + 14 интеграционных; покрытие
  `mc-conf` 100 % функций (437) / 99,36 % строк, workspace 100 % функций / 99,55 %
  строк; `check.sh`, `coverage.sh`, `cargo deny check` зелёные; normal-зависимостей
  по-прежнему 0 у `mc-conf`. Замер XML: Java SAX 12,913 мс (медиана) против своего
  парсера 5,542 мс (только парсер) и 11,300 мс (с деревом `Configuration`) на 50 000
  переменных / 2,4 МиБ; `quick-xml` не подключался.
- Удивило: SAX-сериализатор Java экранирует `\r` как `&#13;`, а `0x7F..=0x9F` и
  не-BMP — десятичными `&#N;`, но оставляет кириллицу и кавычки сырыми, при этом
  control-символы < 0x20 кроме `\t\n\r` дают ошибку; пустые корень/секция/переменная
  самозакрываются `<x/>`, а имена элементов писатель не валидирует. JAXP по умолчанию
  падает на 2,4 МиБ XML с `JAXP00010003` (лимит сущности `[xml]` 100 000) — для замера
  лимит пришлось отключить; свой парсер такого лимита не имеет. В `Properties` строка
  комментария с `\` на конце НЕ продолжается (в отличие от строки значения), а
  `store(Writer)` экранирует `= : # !` и пробел в начале значения, оставляя прочие
  control-символы и не-ASCII сырыми; непарный суррогат Java хранит в `String`, а Rust
  `String` не может — читатель возвращает ошибку формата. BOM в XML запрещён Java
  («Content is not allowed in prolog»), а в properties становится частью ключа. Для
  побайтового golden писателя пришлось вызывать `XmlConfigurationWriter` напрямую в
  порядке `BTreeMap`, потому что `Configuration` в Java обходит `HashMap` недетерминированно.

- **2.3 `mc-prefs`** (2026-12-28). Добавлен крейт `mc-prefs` (2 465 строк Rust:
  `src` 2 067 + тесты 398): `preference` (`MuPreference` 58 меток + `defaults` +
  `AppearanceMode` + `SystemIconsPolicy`), `backup` (`BackupWriter`, `open_reader`,
  `backup_path`), `prefs` (`Preferences`: чтение с миграцией пяти старых ключей,
  запись только известных настроек с удалением `macosx.screen_menu_bar` не на macOS,
  типизированные get/set, события), `paths` (каталог настроек по ОС, XDG-миграция
  `~/.mucommander`, `preferences.xml`/`snapshot.xml`/`.credentials`), `error`
  (`PrefsError`). Golden-фикстуры `docs/fixtures/prefs/`: `preferences.tsv` (58),
  `enums.tsv` (25), `defaults.tsv` (51), `backup.tsv` (10), `migration_read.tsv` (66),
  `write_{mac,nonmac}.{tsv,xml}`, `folders.tsv` (4); в `gen-fixtures` добавлены режимы
  `prefs`/`prefs-folder` и `PrefsProbe.java`. 69 тестов (58 unit + 3 proptest +
  8 fixture); покрытие `mc-prefs` 100 % функций (133) / 99,61 % строк, workspace
  100 % функций (881) / 99,56 % строк; `check.sh`, `coverage.sh`, `cargo deny check`
  зелёные; новых внешних normal-зависимостей нет.
- Удивило: `MuPreference` в Java — enum, а метки и умолчания лежат в `MuPreferences`
  отдельными константами; `MuPreferences.write()` не просто сериализует дерево, а
  пересоздаёт `Configuration`, копируя только 58 известных настроек (неизвестные и
  устаревшие ключи исчезают при сохранении) — это воспроизведено golden-фикстурой
  `legacy_preferences.xml`; при этом Java обходит `HashMap` в произвольном порядке,
  поэтому побайтовый эталон XML пришлось собирать через `TreeMap` (как в 2.2).
  `AppearanceMode.fromString(null)` возвращает `LIGHT`, а `String.trim()` не убирает
  NBSP (`" dark"` → `light`) — оба края проверены. `BackupInputStream` при
  отсутствующей цели читает более крупный `~` (размер отсутствующего файла — 0), а при
  равных размерах выбирает цель; `BackupOutputStream.close(false)` оставляет `~` и не
  трогает цель. `UserPreferencesDir` переносит `~/.mucommander` в
  `$XDG_CONFIG_HOME/mucommander` и использует `mkdir` (без родителей) — в порте
  `create_dir_all`, а миграция не затирает уже существующий XDG-каталог. Windows-ветку
  `PlatformManager` не удалось снять golden-фикстурой: с `-Dos.name=Windows` на Unix-JVM
  `FileFactory` отвергает Unix-пути (`MalformedURLException`), поэтому она покрыта
  только Rust unit-тестами.

- **3.1 `mc-io` потоки** (2026-12-28). Добавлен крейт `mc-io` (3 604 строки
  Rust: `src` 3 139 + тесты 419 + бенч 46; Java-источник этапа 3 190 строк
  вместе с заголовками лицензий, из них `BoundedReader`/`Filtered*`/
  `RandomGeneratorInputStream` не портированы): bounded/counter/checksum-потоки,
  `BufferPool` (`Vec<u8>`, без глобального static), `StreamUtils`
  (`copy_stream*`, `copy_chunk*`, `skip_fully`, `read_up_to`), трейты
  `RandomAccess*`, `BlockRandomInputStream`, `BufferedRandomOutputStream`,
  `MultiOutputStream`, `FileUtils::normalize_with_nfd` (`unicode-normalization`
  0.1, `default-features = false`, MIT/Apache-2.0/Unicode-3.0 — `cargo deny`
  пропускает; +tinyvec, итого normal-зависимостей 11 из 40). Golden-фикстуры
  `docs/fixtures/io/{checksums,streams}.tsv` (4 + 13 строк) сняты с Java
  `CRC32MessageDigest`/`Adler32MessageDigest`/`ChecksumInputStream`/`StreamUtils`/
  `Bounded*`/`Counter*`/`MultiOutputStream`/`ByteCounter`; режим `io` добавлен в
  `Fixtures.java` и `scripts/gen-fixtures.sh`. Тесты: 95 unit + 5 proptest +
  2 fixture (`tests/io_fixture.rs`); покрытие `mc-io` 100 % функций (278) /
  99,50 % строк, workspace 100 % функций (1 159) / 99,55 % строк. Бенчмарки
  `mc_io/buffer_pool_64k` ≈ 7,3 нс и `mc_io/stream_utils_copy_100mib`
  ≈ 1,93 мс (≈ 52 ГиБ/с); `docs/perf/baseline.tsv` обновлён
  (`--update-baseline` из-за новых бенчей и deps 11; `report.md` перегенерирован
  обычным прогоном, PASS); `check.sh`, `coverage.sh`, `cargo deny check` зелёные.
- Удивило: в Java `CounterInputStream.read()` не считает байт `0x00`
  (`if (i > 0)`), а `BoundedInputStream.read()` увеличивает `totalRead` на
  `-1`/EOF, `available()` в `RandomAccessInputStream` возвращает
  `length - offset - 1`, а `skip()` обрезает результат до `int` — в порте
  счётчики считают фактические байты, `skip` без обрезки; `BoundedOutputStream`
  в Java молча усекает буфер больше остатка, но `write(byte[0])` при
  достигнутом пределе бросает исключение — в Rust `Write::write` пустого среза
  возвращает `Ok(0)`, большой буфер пишет частично, а `write_all` поверх лимита
  возвращает ошибку после записи разрешённого остатка; `RandomAccessInputStream`
  не имеет прямого аналога `Reader<char>`, поэтому `BoundedReader` и
  `Filtered*`-базы наследования заменены трейтами (`RandomAccessRead`/
  `RandomAccessWrite`) и композицией; `BufferPool.containsBuffer`/дедупликация
  в safe Rust недостижимы (release забирает `Vec` по владению), а `char[]`/
  `ByteBuffer` сводятся к `Vec<u8>`; `ByteUtils.toHexString` в Java отдаёт
  нижний регистр (в отличие от `mc-util::bytes_to_hex_str`), это закреплено
  фикстурой; `BlockRandomInputStream.seek` в оригинале проверяет
  `newOffset < offset + blockLen` вместо начала блока — в порте используется
  фактическое начало блока; первый вариант бенча 100 МиБ компилятор свернул до
  1,8 мкс (запись в `io::sink` и чтение из `io::repeat`), поэтому копирование
  пишется в прогретую 100-МиБ память с `black_box`; `cargo-llvm-cov` считал
  `const fn`-таблицу CRC32 невызванной — таблица строится лениво через
  `OnceLock`.

- **3.2 `mc-io` кодировки и утилиты** (2026-12-28). Добавлены модули `base64`
  (свой код без зависимостей: 4 таблицы, кодирование/декодирование, потоки с
  переносами `\r\n` после 76 символов, строгая проверка padding), `bom` (5
  констант с сигнатурами/алиасами, `detect_bom`, `BomInputStream`, `BomReader`/
  `BomWriter` для UTF-8/16/32), `encoding_detector` (минимальный: BOM,
  UTF-16 по нулевым байтам, валидный UTF-8; ICU не подключался),
  `binary_detector`, `byte_utils` (`set_bit`, `to_hex_string`; дубль в
  `checksum` удалён). `security/*` проверен — уже закрыт `Digest`/`Crc32`/
  `Adler32` этапа 3.1, `MuProvider` не нужен. Golden-фикстуры
  `io/{base64,bom_stream,bom_writer,bom_instance,bom_reader,binary,byte_utils,encoding}.tsv`
  (125 строк) сняты Java-харнессом (`Fixtures ... io`, +384 строки).
  Тесты `mc-io`: 175 (155 unit + 10 proptest + 10 fixture; +60/+5/+8);
  покрытие `mc-io` 100 % функций (415) / 99,56 % строк, workspace 100 %
  функций (1 296) / 99,56 % строк; `check.sh`, `coverage.sh`, `cargo deny check`
  зелёные; нормальных зависимостей не добавлено (11 из 40). `perf-gate.sh`:
  release-бинарь не пересобирался (размер 319 360 Б, RSS 1 584 КиБ, зависимостей
  11 — как в baseline); при прогоне под фоновой нагрузкой машины (~3,9 load
  average) замеры времени были шумно выше на 14–41 % даже на нетронутых
  `mc_util/non_blank`, поэтому `docs/perf/report.md` и baseline не менялись.
- Удивило: в `BOMConstants` Java пять сигнатур, а не 6, как в тексте этапа;
  `Base64OutputStream` в оригинале вставляет `\r\n` после 76 символов (в
  комментариях сказано 80), а padding не обновляет `lineLength`;
  `Base64InputStream` молча отбрасывает не-алфавитные символы, хотя javadoc
  обещает `IOException` (тест Java ловит ошибку только из-за остатка 3 `=`), а
  `Base64Decoder.decodeAsBytes` требует кратности 4 до потока; на битом
  padding (`====`) Java выдаёт мусорный байт — порт валидирует padding и
  данные после него (`InvalidData`, см. бэклог); `BOMReader.getEncoding()` в
  Java возвращает исторические имена charset (`UTF8`,
  `UnicodeBigUnmarked`, `UnicodeLittleUnmarked`) — порт отдаёт канонические
  имена BOM; алиас `x-UTF-16BE-BOM` есть в константах, но JDK
  `Charset.isSupported` его не знает (Java `getInstance` → null), порт
  разрешает все алиасы; запись UTF-16LE текста, начинающегося с U+0000, даёт
  `FF FE 00 00` = BOM UTF-32LE, и `BomInputStream` (как и Java) выбирает
  самый длинный BOM; ICU-детектор на ASCII возвращает `ISO-8859-1`, а
  минимальный детектор порта — `UTF-8` (в `encoding.tsv` только совпадающие
  случаи, расхождение — в бэклоге); `cargo-llvm-cov` снова счёл `const fn`
  статических таблиц (`Base64Table::preset`, `Bom::new`) невызванными —
  заменены макро-блоком констант и struct-литералами.


- **3.3 `mc-io` остаток и интеграция** (2026-12-28). Проверены оставшиеся классы
  `commons-io`: вне GUI нужен только `ThroughputLimitInputStream` (его использует
  `TransferFileJob`, а лимит меняет `ProgressDialog`); `FailSafePipedInputStream`,
  `FixedByteArrayOutputStream`, `SinkOutputStream` и `SilenceableOutputStream` не
  портированы (причины — в бэклоге). Добавлен модуль `throughput` (467 строк
  с unit-тестами): `ThroughputLimiter` (клон-хендл на `Arc<Mutex<Counter>>` +
  `Condvar`, окно — секунда `Instant`, `Option<u64>` вместо `-1`/`0`) и
  `ThroughputLimitInputStream` (`with_limit`/`with_limiter`, `get_ref`/`get_mut`/
  `into_inner`, `set_underlying_input_stream`, `skip`, `Read`). Golden-фикстура
  `docs/fixtures/io/throughput.tsv` (7 кейсов, `Fixtures.java` +87 строк) и
  `tests/io_fixture.rs`; интеграционные тесты `tests/integration.rs` (3 сценария:
  файловый конвейер, BOM/Base64 round-trip, блокировка лимитом `Some(0)` и
  разблокировка из другого потока). Тесты `mc-io`: 194 (170 unit + 10 proptest +
  11 fixture + 3 интеграционных; +15/+1/+3); покрытие `mc-io` 100 % функций (453) /
  99,56 % строк, workspace 100 % функций (1 334) / 99,58 % строк; `check.sh`,
  `coverage.sh`, `cargo deny check`, `perf-gate.sh` зелёные (baseline не менялся);
  зависимостей по-прежнему 11 из 40. Фаза 3 закрыта (3 этапа из 3).
- Удивило: из пяти классов остатка `commons-io` вне GUI нужен ровно один —
  `ThroughputLimitInputStream`; `FailSafePipedInputStream`, `FixedByteArrayOutputStream`
  и `SinkOutputStream` в оригинале не используются (кроме собственных тестов или
  закомментированного кода), а `SilenceableOutputStream` — только в
  `SwingFileIconProviderImpl`. В Java `ThroughputLimitInputStream.read()` считает
  байт только при `i > 0` (как и `CounterInputStream`, теряет `0x00`), а
  `read(byte[0])` при лимите `0` блокируется навсегда — в порте пустой срез
  возвращает `Ok(0)`, а `NUL` учитывается. `setThroughputLimit` из другого потока
  в Java работает через `synchronized(this)`, но в Rust `Read::read` требует
  `&mut self`, поэтому лимит вынесен в клонируемый `ThroughputLimiter`; clippy
  `significant_drop_tightening` требует отпускать mutex перед `notify_all` —
  пропущенного пробуждения нет, так как запись лимита идёт под тем же mutex.
  Секунда в оригинале календарная (`System.currentTimeMillis()/1000`), в порте —
  монотонное окно `Instant`; для детерминированного теста сброса квоты без
  секундного сна тест перематывает `start` через `Arc::get_mut`.

- **5.1 `mc-archive`** (2026-12-28). Создан крейт `mc-archive` (4 601 строка Rust с тестами:
  `src` 4 503 + `tests/properties.rs` 98; normal-зависимости — workspace-крейты `mc-vfs`
  и `mc-io`): форматы `ArchiverFormat` и `normalize_entry_path`/`check_password`,
  `ArchiveEntry` и `ArchiveEntryTree`, `ArchiveEntryIterator`, `Archive` (ленивый итератор
  записей + поток содержимого), `ArchiveFormatProvider`/`ArchiveRegistry` с
  `ArchiveResolver`, `ArchiveWriter`/`SingleFileArchiveWriter`/`write_archive_entry`,
  `ArchiveLimits`/`sanitize_entry_path`/`ExtractionGuard`/`copy_entry_limited`,
  `extract_archive` (zip-slip, симлинки, бомбы) и read-only VFS-обёртки
  `ArchiveFile`/`ArchiveEntryFile`. В `mc-vfs` добавлены `File::parent_archive`,
  `FileHandle::parent_archive` и хук `ArchiveResolver` в `SchemeRegistry` с разбором пути
  по `PathTokenizer` (закрыты #38, #42, #45). Golden-фикстуры `docs/fixtures/archives/`
  (+5 файлов, `Fixtures ... archive`), proptest (5 свойств), fuzz-цель `archive_paths`:
  1 032 966 запусков за 21 с, падений нет. Тесты: `mc-archive` 76 unit + 5 integration,
  workspace 1 106 → 1 189 (+83: `mc-archive` 81, `mc-vfs` +2; плюс 11 doctests);
  покрытие workspace 100 % функций (3 628) / 99,22 % строк, `mc-archive` 100 % функций
  (366) / 99,50 % строк; `check.sh`, `coverage.sh`, `cargo deny check` зелёные; новых
  внешних зависимостей нет.
- Удивило: в Java `ArchiveEntryTree.addArchiveEntry` при замене существующего узла
  каталогом не выставляет `exists = true` (порт и golden сохранили это), а файлы с
  одинаковым путём добавляются отдельными листьями; `ArchiveEntry.getName()` на пустом
  пути бросает `StringIndexOutOfBoundsException` — в Rust возвращается `""` (отмечено
  в #63); `ArchiveEntry.hashCode` в Java не согласован с `equals` для `dir//` vs `dir`,
  в Rust хеш снимает все завершающие `/`; подсчёт llvm-cov по функциям в `mc-archive`
  показал, что недостижимые `ok_or_else`-замыкания считаются отдельными функциями —
  ошибки заменены на `let-else`/`From` без замыканий.


## Журнал калибровки

Заполняется по факту первых этапов; после 1.1 пересчитать `Этапов` в сводной таблице.

| Дата | Этап | Факт: токенов | Факт: строк Rust | Вывод / правка коэффициента |
|---|---|---|---|---|
| 2026-12-28 | 0.1 | ~0,05 млн (оценка) | 65 (каркас + smoke-крейт, без docs) | инфраструктурный этап, коэффициент не меняет |
| 2026-12-28 | 0.2 | ~0,15 млн (оценка) | 0 (Java-харнесс + bash ≈ 430 строк) | инфраструктурный этап, коэффициент не меняет |
| 2026-12-28 | 0.3 | ~0,25 млн (оценка) | 289 (mc-testkit + пример-тест; Java-харнесс 618 строк, bash 99) | инфраструктурный этап, коэффициент не меняет |
| 2026-12-28 | 0.4 | ~0,2 млн (оценка) | 477 Rust (mc-cli + mc-sys-proc + bench) + 282 bash (perf-gate.sh) | инфраструктурный этап, коэффициент не меняет |
| 2026-12-28 | 1.1 | ~0,35 млн (оценка) | 2 308 (`mc-util` src вместе с тестами; Java-источник 2 740 строк с заголовками лицензий) | 0,84 × Java LOC (ниже коэффициента 1,5×: пропущены `AlteredVector`/`Enumerator`/`CollectionUtils.reverse`, `LruCache` объединён, `LocaleUtils` сведён к нормализации тега); фаза 1 по формуле 1,5×3 557/4 000 = 1,33 → 2 этапа остаются, сводная таблица не меняется |
| 2026-12-28 | 1.2 | ~0,2 млн (оценка) | 967 (`mc-runtime` src вместе с тестами; Java-источник 755 строк с заголовками) | 1,28 × Java LOC; `JavaVersion` не портирован (заменён `RuntimeInfo`), версия ОС — без JVM; фаза 1 закрыта (2 этапа из 2) |
| 2026-12-28 | 2.1 | ~0,35 млн (оценка) | 2 250 (`mc-conf` src 1 986 вместе с тестами + 264 интеграционный тест; Java-источник 2 104 строки шести классов без обёрток-эксплореров) | 1,07 × Java LOC (внутри коэффициента 1,5×; `ConfigurationSection` публичный, события переведены на канал, типизированные ошибки — один enum; `quick-xml` пока не подключался — выбор парсера в 2.2) |
| 2026-12-28 | 2.2 | ~0,45 млн (оценка) | `mc-conf` 5 306 строк (src+tests; +3 056 к 2.1): `xml.rs` 1 123, `io.rs` 835, `properties.rs` 673, `io_fixture.rs` 237, `fuzz_robustness.rs` 106, `section.rs` +60, `config.rs` +12, fuzz-цели 22; Java-источник I/O ~1 400 строк с заголовками + `java.util.Properties` как эталон | ~2,2 × Java LOC (выше 1,5×: собственный XML-парсер вместо зависимости, property-формат и golden-тесты; этап уложился в бюджет; фаза 2 — 1 этап из 3 остался) |
| 2026-12-28 | 2.3 | ~0,4 млн (оценка) | 2 465 (`mc-prefs` src 2 067 + тесты 398; Java-источник `preferences` 1 704 + `UserPreferencesDir` ~100 строк + заголовки лицензий) | ~1,4 × Java LOC; фаза 2 закрыта (3 этапа из 3); в `mc-prefs` только внутренние зависимости, golden-фикстуры и `PrefsProbe.java` (30 строк) в Java-харнессе |
| 2026-12-28 | 3.1 | ~0,5 млн (оценка) | 3 604 (`mc-io`: src 3 139 + тесты 419 + бенч 46; Java-источник 3 190 строк с заголовками, из них часть классов не портирована) | ~1,1 × Java LOC; `BoundedReader`/`Filtered*`/`RandomGeneratorInputStream` исключены (нет аналога/наследования), `StreamUtils` сведён к методам без stdlib-эквивалента, `BufferPool` только `Vec<u8>`; golden-фикстуры `io/` и 2 бенча; фаза 3 — 1 этап из 3 |
| 2026-12-28 | 3.2 | ~0,35 млн (оценка) | 2 023 строки в 5 новых модулях `mc-io` вместе с unit-тестами + 289 строк интеграционных/proptest-тестов; Java-источник 2 022 строки с заголовками (`security/*` 239 строк уже закрыт в 3.1) | ~1,15 × Java LOC; свой Base64/BOM/минимальные детекторы без новых зависимостей; 8 golden-файлов (125 строк) в `io/`; фаза 3 — 2 этапа из 3 |
| 2026-12-28 | 3.3 | ~0,15 млн (оценка) | 467 строк `throughput.rs` вместе с unit-тестами + 119 строк `tests/integration.rs` + 97 строк fixture-теста; Java-источник `ThroughputLimitInputStream` 279 строк с заголовками, остальные 4 класса не портированы; Java-харнесс +87 строк | ~2,0 × Java LOC (многопоточная обвязка `Mutex`/`Condvar` + 15 unit и 4 интеграционных/golden теста); фаза 3 закрыта (3 этапа из 3) |

- **4.1 Инварианты VFS** (2026-12-28). Создан крейт `mc-vfs` (2 651 строка
  Rust: `src` 2 344 + тесты 307): `FileUrl`, `DefaultSchemeParser`/
  `SearchSchemeParser`, `DefaultSchemeHandler`, `SchemeRegistry`, `PathCanonizer`/
  `DefaultPathCanonizer`, `Credentials`/`AuthenticationType`, `url_codec`
  (свои `URLEncoder`/`URLDecoder` UTF-8), `UrlError`, `protocol`. Golden-фикстуры
  `url/urls.tsv` (65) и `url/codec.tsv` (24) сняты Java-харнессом (+108 строк в
  `Fixtures.java`), `tests/url_fixture.rs` сверяет их и `canonizer/canonizer.tsv`;
  proptest (5 свойств) и fuzz-цель `file_url`. Тесты `mc-vfs`: 77 (68 unit + 5
  proptest + 4 fixture); покрытие `mc-vfs` 100 % функций (185) / 98,6 % строк,
  workspace 100 % функций (1 519) / 99,45 % строк; `check.sh`, `coverage.sh`,
  `cargo deny check`, `perf-gate.sh` зелёные (baseline: `deps_crates` 11→12 —
  новый рабочий крейт в `cargo tree`), внешних зависимостей не добавлено.
- Удивило: в Java `FileURL` парсер ломается на `http://example.com?x/y` (query
  до `/` даёт `StringIndexOutOfBounds` — в фикстуре `err`) и на
  `ftp://user@host:2121/path` (двоеточие порта попадает в разбор password:
  `substring(10,4)` → ошибка; `user@host/path` без порта разбирается) — оба
  поведения воспроизведены golden-фикстурой; `UNC`-путь на не-Windows
  превращается в `smb://…`, но остаётся с обработчиком по умолчанию
  (`NO_AUTHENTICATION`, без guest-креденшелов), потому что `handler` выбран до
  парсинга; `file:///` печатается как `file://` (host null и path `/`), а
  `http://example.com/` — без завершающего `/`; `DefaultPathCanonizer` удаляет
  `.`/`..` без защиты от ухода выше корня (`/../../..` → `""`) и вечно
  зацикливается при `tildeReplacement = "~"` (в порте вставленный текст `~`
  повторно не заменяется).

- **4.2 `AbstractFile`** (2026-12-28). В `mc-vfs` добавлены `src/file.rs` (2 578
  строк с unit-тестами), `tests/file_fixture.rs` (159) и 4 fixture-файла
  `docs/fixtures/file/` + 122 строки Java-харнесса; тесты `mc-vfs` 118 (+41),
  покрытие `mc-vfs` 100 % функций / 99,37 % строк, workspace 100 % функций
  (1 783) / 99,55 % строк, `check.sh`/`coverage.sh`/`cargo deny check` зелёные.
  Реализованы трейт `File`, `FileHandle`, `DummyFile` (без прав), `FileOperation`,
  `FileError`, Java-совместимый `java_hash_code`, `java_string_compare` и
  базовые операции (`copy_to`/`move_to`/`deleteRecursively`/checksum/потоки).
- Удивило: в `AbstractFile`/`FileURL` вообще нет `compareTo` — планируемая
  «Java-семантика compareTo» на деле означает порядок `String.compareTo` по
  UTF-16 code units (эмодзи `😀` сортируется раньше `U+FFFD`, хотя Rust
  `char`-порядок даёт обратное) — вынесено в `java_string_compare` и golden
  `file/pairs.tsv`; Java `hashCode` не учитывает пароль credentials (равные по
  логину URL с разными паролями имеют одинаковый hash, но `equals` — false), а
  `removeTrailingSeparator` на строке `"\\"` с разделителем `"\\"` падает с
  `StringIndexOutOfBoundsException` (в порте возвращает `"\\"`).
- Также удивило: `file:///` в `AbstractFile.getAbsolutePath(false)` даёт
  `file:/` (снимается последний `/` из `file://`), а `DummyFile.getName()` для
  `http://example.com` возвращает host `example.com`, поэтому `getExtension()`
  для корня даёт `com`.

- **4.3 Атрибуты и права** (2026-12-28). В `mc-vfs` добавлены `permissions.rs`
  (505 строк) и `attributes.rs` (677 строк), права в трейте `File`
  (`permissions*`, `change_permissions*`, `import_permissions*`), golden
  `file/permissions.tsv` (688), `pad_permissions.tsv` (10), `attributes.tsv` (4),
  `synced_attributes.tsv` (11) + 356 строк в `Fixtures.java`; тесты `mc-vfs`
  118 → 146, покрытие `mc-vfs` 100 % функций (576) / 100 % строк (4 234),
  workspace 100 % функций (1 910) / 99,57 % строк.
- Удивило: в Java `getPermissionsString` всегда печатает тройку `user` (даже
  при маске 0), а `group`/`other` — только если в маске есть бит
  соответствующей тройки, при этом сами биты не маскируются (`mask=0200` и
  права `0644` дают `-rw-`); `SyncedFileAttributes` не переопределяет
  `isSymlink`, поэтому этот геттер не запускает обновление, а сеттеры не
  сбрасывают срок истечения; `padPermissions` берёт маску результата у
  `defaultPermissions`, а не у source; частичные маски (`SMB` — чтение/запись,
  `LocalFile` — только `user` 0700) показывают, что ACL-семантика оригинала
  сводится к битам и маске.

- **4.4 Фабрика и провайдеры** (2026-12-28). В `mc-vfs` добавлены
  `src/factory.rs` (499), `src/proxy.rs` (1 040), `src/test_support.rs` (402),
  `tests/factory_fixture.rs` (1 295) и 6 golden-файлов
  `docs/fixtures/factory/` + 893 строки в `Fixtures.java`; тесты `mc-vfs`
  146 → 181, покрытие `mc-vfs` 100 % функций (850) / 99,55 % строк, workspace
  100 % функций (2 184) / 99,56 % строк, `check.sh`/`coverage.sh` зелёные.
  Реализованы `ProtocolProvider` + роль `FileFactory` в `SchemeRegistry`
  (реестр провайдеров, аутентификация, get_file, временные файлы),
  `CredentialStore` + `AuthException`, `ProxyFile`, `CachedFile` и
  `FileHandle::ancestor*`/`has_ancestor*`; `Credentials::masked_password`
  приведён к Java-семантике.
- Удивило: Java `Credentials.getMaskedPassword()` — это `replaceAll(".", "*")`,
  и regex-точка не совпадает с переводами строк (`\n`, `\r`, `\u0085`,
  `\u2028`, `\u2029`), а суррогатную пару эмодзи считает одним символом;
  `FileFactory` аутентифицирует URL и для `AUTHENTICATION_OPTIONAL`, но
  пропускает аутентификацию для схемы `file`; явный `null`-authenticator
  отключает даже default; `ProxyFile.isFileOperationSupported` через рефлексию
  учитывает переопределённые в подклассе методы без `@UnsupportedFileOperation`
  (заглушка с `getInputStream`/`getFreeSpace`/`getTotalSpace` получает
  `READ_FILE,GET_FREE_SPACE,GET_TOTAL_SPACE`); `CachedFile` не кэширует
  `getVolume`, `getBaseName` и `getChangeablePermissions`, хотя кэширует
  `getRoot`/`getPermissionsString`; в `file_factory.tsv` `file:///tmp/...`
  печатается как `file:///tmp/...`.

- **4.5 Локальная ФС** (2026-12-28). Добавлены `mc-sys-fs` (320),
  `mc-sys-watch` (426), `mc-vfs-local` (src 3 525 + тесты 308 + bench 41),
  `mc-vfs/src/monitor.rs` (258) и правки `file.rs`/`test_support.rs`; golden
  `local/` (2 файла, +125 строк в `Fixtures.java`); тесты `mc-vfs-local` 98,
  `mc-vfs` 181 → 189, workspace 901; покрытие workspace 100 % функций (2 576) /
  99,27 % строк; листинг 10 000 файлов — 5,31 мс (бюджет ≤ 40 мс, Java 12,7 мс
  warm / 286,5 мс cold); `deps_crates` 12 → 15 (три workspace-крейта, внешних
  зависимостей не добавлено); `check.sh`, `coverage.sh`, `cargo deny check`,
  `perf-gate.sh` зелёные.
- Удивило: `File.setReadable/setWritable/setExecutable(boolean)` в Java меняет
  только бит владельца (`ownerOnly=true`), поэтому `changePermission(USER, …)`
  трогает лишь `0400/0200/0100`, а не все три группы (проверено на JVM и
  закреплено `permissions_ops.tsv`); `RandomAccessFile(file, "rw")` создаёт
  файл при отсутствии (как `getRandomAccessOutputStream`); `kqueue` с
  `EVFILT_VNODE` на каталоге macOS не замечает изменение содержимого файла
  (только записи каталога), поэтому `LocalMonitoredFile` при разовой проверке
  сначала сравнивает дату, как Java; `LocalFile.getCanonicalPath()` добавляет
  завершающий `/` для каталогов, а `File.getCanonicalPath()` — нет;
  `File.canRead()` на Unix соответствует `access(2)` (mode `0000` → `----`), а
  не битам режима.

- **4.6 Быстрые пути копирования** (2026-12-28). Добавлены
  `mc-sys-fs` вызовы (`copy_file_range`, `FICLONE`, `clonefile`, `fcopyfile`,
  `CopyFileExW`; +5 тестов), `mc-vfs/src/ops.rs` (1 222 строки с тестами:
  `CopyOptions`/`CopyMonitor`/`CopyStats`, `copy_file`, `move_file`,
  `File::copy_file_fast`), `mc-vfs-local/src/copy.rs` (512 строк с тестами:
  Auto/Reflink/Buffered, реф-линк через временный файл + rename, порог
  `REFLINK_MIN_SIZE = 1 МиБ`, resume/лимит/отмена), `LocalFile::copy_file_fast`
  и `tests/copy_ops.rs` (4); `FileHandle::copy_to` для файлов переведён на
  `ops::copy_file`. Тесты workspace 901 → 940, покрытие 100 % функций
  (2 753) / 99,18 % строк, `check.sh`/`coverage.sh`/`cargo deny check`
  зелёные. Бенчи: 1 ГиБ Auto 0,181 мс, Buffered 656,5 мс; 10 000 мелких
  файлов Auto 770,0 мс, Buffered 568,5 мс; `cp` 1 ГиБ ≈ 0,53 с, 10 000
  файлов ≈ 1,66 с, Java 1 ГиБ 436,4 мс; baseline perf-gate обновлён
  (`deps_crates` 15).
- Удивило: на APFS `clonefile` для 1 ГиБ занимает ~0,18 мс (реф-линк), но на
  10 000 мелких файлов `clonefile`+rename был в 3,4 раза медленнее буферного
  копирования (1,95 с против 0,57 с), поэтому `Auto` пробует реф-линк только
  с 1 МиБ, а мелкие файлы копирует `fcopyfile`/буфером; `fcopyfile(3)` с
  `COPYFILE_DATA` на каталоге macOS не возвращает ошибку (в тесте ошибка
  получена на read-only дескрипторе приёмника); буферный fallback Rust на
  1 ГиБ даёт 656,5 мс в criterion (устойчивый режим; на коротком прогоне —
  374–447 мс, паритет с Java 373–436 мс, уточнено в 4.9), а путь `Auto` с
  реф-линком на два-три порядка быстрее; `FileHandle::copy_to`
  теперь сохраняет дату/права файлов (как `TransferFileJob`), тогда как
  Java `AbstractFile.copyTo` их не сохранял.
- **4.7 Фильтры** (2026-12-28). Добавлен крейт `mc-filter` (1 137 строк
  `src/lib.rs` + 221 строка `tests/filter_fixture.rs` + 553 строки
  `tests/properties.rs`; Java-источник — 37 классов / 2 572 строки): трейт
  `FileFilter`, `StringFilter` (`Name`/`Path`, equals/starts_with/ends_with/
  contains/extension/regex), `AttributeFilter`, `OperationFilter`,
  `SizeFilter`/`DateFilter` с `Comparison`, `PassThroughFilter`, комбинаторы
  `AndFilter`/`OrFilter`/`NotFilter`, `ls`; golden-фикстура `filters/results.tsv`
  (28 кейсов) проходит без изменений, proptest — 8 свойств против наивных
  реализаций. Тесты `mc-filter` 31, workspace 940 → 971; покрытие `mc-filter`
  100 % функций (103) / 100 % строк (634), workspace 100 % функций (2 858) /
  99,20 % строк; `scripts/check.sh`, `scripts/coverage.sh`, `cargo deny check`,
  `scripts/perf-gate.sh` зелёные; normal-зависимостей 15 → 21 (`mc-filter` +
  `regex`/`regex-automata`/`regex-syntax`/`aho-corasick`/`memchr` — `regex` уже
  был в `Cargo.lock` dev-зависимостью criterion), baseline обновлён (бенчи в
  пределах шума, максимальное отклонение +3,4 %).
- Удивило: в Java `AbstractFileFilter.filter(FileSet)` и
  `AbstractCriterionFilter.filter(C[])` игнорировали `inverted` (использовали
  `reject`/`accept`), а `LocalFile.ls(FilenameFilter)` через адаптер звал
  `accept(name)` и тоже терял инверсию — в порте все пакетные методы идут
  через `matches`; пустой `OrFileFilter`, вопреки ожиданию, принимает всё, а
  не ничего (как и пустой `AndFileFilter`); `attr_directory` в фикстуре
  матчит `link-subdir` (Java `File.isDirectory()` следует симлинку), а
  `attr_symlink` — обе ссылки; `StringFilter::regex` обязан анкорить шаблон
  (`\A(?:…)\z`), иначе `a|ab` на «ab» в Rust regex даёт более короткое
  совпадение `a`; Java `Pattern.CASE_INSENSITIVE` без `UNICODE_CASE` — только
  ASCII, а `regex` в Rust регистронезависим по Unicode.
- **4.8 Утилиты VFS** (2026-12-28). В `mc-vfs` добавлены `util/` (1 903 строки
  с тестами: `path_utils`, `path_tokenizer`, `file_comparator`, `file_set`,
  `windows_filename`, `fixture_tests`), `mime_types.rs` + встроенный
  `resources/mime.types` (100 строк), `mac_os_system_folder.rs` (329 строк);
  `LocalFile::is_system` на macOS переведён на `MacOsSystemFolder`, локальная
  `path_depth` заменена общим `get_depth`; `FileComparator` +
  `resolve_destination`/`PathTokenizer`/`FileSet` закрывают утилиты
  `commons-file/util`. Golden-фикстуры `docs/fixtures/util/` (6 файлов, +469 строк
  Java-харнесса и 9 строк `gen-fixtures.sh`) проходят в `util::fixture_tests` (5 тестов) и
  `mc-vfs-local/tests/util_fixture.rs` (1 тест). Тесты workspace 971 → 1 033;
  покрытие workspace 100 % функций (3 037) / 99,23 % строк, новые модули —
  100 % функций; `check.sh`, `coverage.sh`, `cargo deny check` зелёные;
  зависимостей не добавлено. Не портированы с обоснованием (бэклог #57):
  `FileMonitor`-опрос, `Chmod`, `C`/`CLibrary`, Windows JNA, `ResourceLoader`,
  `compat`, `icon`.
- Удивило: в Java `MacOsSystemFolder` 35 констант (не 36), а его `paths` —
  `null` на не-macOS (в порте проверка пути платформонезависима, ОС проверяет
  `LocalFile`); `FileComparator` использует ICU `Collator`, поэтому
  `20_test` < `201_test` в Java, тогда как `String.compareTo` даёт обратный
  порядок — фикстура компаратора ограничена locale-нейтральными именами, а
  возврат к collation отложен в 11.2 (#56); `PathUtils.resolveDestination`
  при `Objects.equals(parent, destFile.getParent())` лишь повторно кэширует
  тот же родитель; `PathUtils.getDepth` считает разделители «внутри» пути, а
  не фрагменты (для `C:\home` с разделителем `\` глубина 2); `mime.types`
  оригинала не знает `gz` (есть только `gtar`/`tar`), а повторяющиеся
  расширения перекрываются последней строкой (как в `Hashtable`).
- **4.9 Приёмка VFS** (2026-12-28). Доделан `mc-cli` (команды `ls`, `stat`,
  `find`, `cp`, `mv`, `rm`; 59 unit + 10 интеграционных тестов), `--stats`
  отдаёт `key=value` для `perf-gate`. В `mc-vfs` добавлены `FileStat` и
  `File::children_with_stat`; `LocalFile` получает атрибуты пакетно через
  `mc-sys-fs::list_dir_attrs` (`getattrlistbulk` на macOS, `stat`/`access` на
  остальных ОС), `LocalFile::from_path` и `canonicalize_local` канонизируют
  существующий префикс несуществующего пути. В `mc-vfs-local::copy` — проверки
  same-inode/FIFO/ссылки-приёмника, на macOS удалён медленный `fcopyfile(3)`.
  Golden-фикстуры `docs/fixtures/ops/` (2 файла, 21+10 кейсов, +126 строк
  `Fixtures.java`) проходят в `ops_fixture.rs` (2 теста); `build_listing_tree`
  вынесен в `mc-testkit`. Добавлена fuzz-цель `vfs_paths`; она нашла панику
  `remove_leading_fragments` на пустом разделителе (исправлено), финальные
  прогоны четырёх целей (13,37/14,32/6,14/1,77 млн запусков) чистые. Замеры:
  листинг 10 000 файлов с атрибутами 7,48 мс (criterion) / 9,88 мс (CLI),
  против Java 286,5 мс и бюджета 40 мс; копирование 1 GiB `Auto` 0,185 мс
  (реф-линк), `Buffered` 669,1 мс в criterion (устойчивый режим; короткий
  прогон 374–447 мс паритетен Java 373–436 мс), `cp` 1,39 с (в 4.6 было
  0,53 с); 10 000 мелких файлов `Auto` 611,5 мс / `Buffered` 582,8 мс;
  baseline обновлён (`list_dir_10k_with_stat`, `list_dir_10k_stat_per_file`).
  Тесты workspace 1 033 → 1 106 (+73), покрытие 100 % функций (3 243) /
  99,21 % строк; `check.sh`, `coverage.sh`, `deny`, `perf-gate.sh` зелёные;
  внешних зависимостей не добавлено. Фаза 4 закрыта (9 этапов из 9).
- Удивило: `getattrlistbulk(2)` отдаёт права только текущего процесса
  (`ATTR_CMN_USERACCESS`) и для ссылок/точек монтирования/firmlink'ов требует
  дозапроса по пути; `fcopyfile(3)` на внешнем APFS-томе оказался в десятки
  раз медленнее буферного цикла (35–46 с на 256 МиБ против 0,27 с), а на
  10 000 мелких файлов внутреннего SSD его удаление ускорило `Auto` с 787 до
  611,5 мс; `clonefile` между томами падает и уходит в буфер;
  `File.getCanonicalPath` в Java канонизирует и несуществующий хвост пути, а
  `std::fs::canonicalize` — нет (из-за этого не ловился приёмник внутри
  источника через симлинк); fuzz-цель `vfs_paths` нашла реальную панику на
  пустом разделителе (`remove_leading_fragments("\n", "", 2)`), которой не
  было в ручных тестах.

## Бэклог

| # | Что | Откуда | Решение |
|---|---|---|---|
| 1 | Плагины (`ExtensionManager`) | `core/extension` | не портируем в v1 |
| 2 | Терминал (`ui/terminal`, `pty4j`, `jediterm`) | core/ui | после GUI |
| 3 | Экзотические протоколы (`ovirt`, `vsphere`, `hadoop`, `adb`, `registry`, `gdrive`, `onedrive`, `dropbox`, `gcs`) | фаза 7 | после MVP |
| 4 | Windows-интеграция | фаза 10 | после MVP |
| 5 | CI (GitHub Actions: check.sh + coverage) | вне этапов фазы 0 | coverage.sh готов (0.3); добавить workflow после 0.4 |
| 6 | `AlteredVector`/`VectorChangeListener`, `Enumerator` (`commons-collections`) | этап 1.1 | не портировать: итераторы std + явное обновление состояния в GUI; вернуться к каналу событий только при реальном потребителе (менеджеры закладок/креденшелов, фаза 8) |
| 7 | `CollectionUtils.reverse()` | этап 1.1 | покрыто `Iterator::rev()`; свой код не нужен |
| 8 | `StringUtils.equals(s1, s2, Locale)` (Java `Collator`) | этап 1.1 | вернуться в фазе 8.3 (переводы) или 11.2 (сортировка имён) после выбора Unicode-collation |
| 9 | `Configuration.remove<Type>Variable`-перегрузки (`removeListVariable`, `removeIntegerVariable`, …) | этап 2.1 | не портированы: в оригинале не используются; заменяются `remove_variable` + разбором результата |
| 10 | Экспоненциальный формат float/double как в Java (`1.0E7`) | этап 2.1 | `format_float`/`format_double` дают round-trip `Debug` (`10000000.0`); вернуться при проверке миграции настроек 2.3, если в файлах встретятся дробные с большими/малыми порядками |
| 11 | Hex-float литералы Java (`0x1p3`) в разборе `f32`/`f64` | этап 2.1 | не поддерживаются (в настройках muCommander не встречаются); добавить при необходимости |
| 12 | Произвольные `Charset` в `FileConfigurationSource` (Java-конструкторы с `Charset`) | этап 2.2 | портирован только UTF-8 (как `MuConfigurationFile` и умолчание Java); прочие кодировки — после `mc-encoding` (этап 8.3) |
| 13 | Непарные суррогаты в `\uXXXX` property-формата | этап 2.2 | `PropertiesReader` возвращает `ConfIoError::Format` (Rust `String` не хранит непарные суррогаты, Java хранит в UTF-16); расхождение только на битых файлах |
| 14 | Прогон `cargo-fuzz` целей `xml_reader`/`properties_reader` | этап 2.2 | цели и `fuzz/README.md` добавлены; разовые прогоны выполнены на этапе 4.9 (6,14 и 1,77 млн запусков, чисто), в `cargo test` идут proptest-проверки `fuzz_robustness.rs`; вынести в CI/nightly |
| 15 | Чтение окружения для каталога настроек (`HOME`/`USERPROFILE`/`APPDATA`/`XDG_CONFIG_HOME`) и обёртка над `PlatformManager`/`MuConfigurations` | этап 2.3 | `mc-prefs::paths` даёт чистые функции и `prepare_preferences_folder`; обёртку, читающую env и выбирающую каталог по текущей ОС, добавить в `mc-app` (или перед этапом 12), там же решить судьбу статического `MuConfigurations` |
| 16 | Golden-фикстура Windows-ветки каталога настроек | этап 2.3 | не снята: Java `FileFactory` на Unix-JVM с `-Dos.name=Windows` не разбирает Unix-пути; ветка `%APPDATA%/muCommander` и `~/muCommander` покрыта Rust unit-тестами; переснять на Windows-раннере после MVP |
| 17 | `MuSnapshotFile`/`MuConfigurationFile` как отдельные классы | этап 2.3 | сведены к `paths::snapshot_file`/`preferences_file` и `Preferences`; сам формат snapshot (`mc-snapshot`) — этап 8.8 |
| 18 | Отличие `write()` при ошибке сериализации | этап 2.3 | Rust удаляет частичный `~` и не трогает цель; в Java `try/finally close()` мог перенести частичный файл на цель при ошибке XML-писателя — оставлено безопаснее (цель не теряется); если нужна побайтовая совместимость с багом, пересмотреть |
| 19 | `StreamUtils.transcode` (смена произвольных charset) | этап 3.1 | не портирован: вне `commons-io` не вызывается; минимальный набор UTF-8/UTF-16/UTF-32 закрыт `mc-io::bom` (3.2), произвольные charset — в `mc-encoding` (8.3) |
| 20 | `BoundedReader`, `FilteredOutputStream`, `FilteredRandomOutputStream`, `FilterRandomAccessInputStream`, `RandomGeneratorInputStream` | этап 3.1 | не портированы: в Rust нет `Reader<char>`, делегирующие базы заменены трейтами `RandomAccessRead`/`RandomAccessWrite`, генератор случайных данных заменён `mc_testkit::deterministic_bytes`; вернуться при реальном потребителе |
| 21 | `StreamUtils.{read_fully, read_until_eof, read_as_string, fill_with_constant}` | этап 3.1 | не дублируются: `Read::read_exact`, `io::copy(..., sink())`, `Read::read_to_string` (UTF-8), `io::repeat(value).take(len)`; обёртки добавить, если понадобится Java-совместимый API |
| 22 | Дайджесты кроме CRC32/Adler32 (MD5/SHA для проверки контрольных сумм в `TransferFileJob`/`SplitFileJob`) | этап 3.1 | `Digest`-трейт готов; подключить крейт хеша (`md-5`/`sha2`) в фазе 8 при порте job-ов, сейчас зависимости не тянуть |
| 23 | `BufferPool` для `char[]`/`ByteBuffer`/`CharBuffer`, глобальный статический пул и `containsBuffer` | этап 3.1 | оставлен только `Vec<u8>`-пул как экземпляр; в Rust `char`-потоков нет, владение `Vec` исключает дубликат; вернуться при профилировании горячего пути |
| 24 | `mark`/`reset`/`available`/`close` потоков, `MultiOutputStream.remove/contains/enum`, `CounterInputStream`-`close` | этап 3.1 | в Rust `close` — `Drop`, `mark/reset` у случайного доступа — `get_offset`+`seek`, `available` отсутствует в `std::io::Read`, список приёмников — `Vec<W>`; добавлять только под конкретного потребителя |
| 25 | `BoundedInputStream.skip`/`CounterInputStream.skip` как вычитывание в буфер | этап 3.1 | у `Read` нет `skip`; для потоков с `Seek` вызывающий использует `RandomAccessRead::skip` (seek), текущая реализация корректна для сетевых/архивных потоков |
| 26 | Полный ICU-подобный детектор кодировок (ASCII → `ISO-8859-1`, CP1251/Shift_JIS/…) | этап 3.2 | минимальный детектор (BOM/UTF-16/валидный UTF-8) осознанно; расширить в `mc-encoding` (8.3) или `mc-viewer-text` (9.1), если понадобится; `io/encoding.tsv` покрывает только совпадающие с ICU случаи |
| 27 | `BomReader`/`BomWriter` для произвольных `Charset` (ISO-8859-1 и др.) и потоковый `Reader<char>` | этап 3.2 | поддержаны 5 Unicode-кодировок BOM; `BomReader::read_to_string` читает остаток целиком в `String`; вернуться в 8.3/9.1 |
| 28 | Строгая проверка padding в Base64 (расхождение с Java на битых входах) | этап 3.2 | Java `Base64Decoder.decode("====")` возвращает мусорный байт; порт отвергает неверный padding и данные после него `InvalidData`; если нужна побайтовая совместимость с багом — пересмотреть (сейчас безопаснее) |
| 29 | `Bom::get_instance` и алиас `x-UTF-16BE-BOM` | этап 3.2 | Java возвращает null (JDK `Charset` не знает алиас), порт разрешает все алиасы из `BOMConstants`; при необходимости повторить ограничение JVM |
| 30 | `Base64InputStream`/`Base64OutputStream` `mark/reset/available/close` и `Base64Encoder.encode(byte[], off, len)` | этап 3.2 | не портированы (срезы Rust, `Drop`/`finish`); добавлять только под конкретного потребителя |
| 31 | `FailSafePipedInputStream` | этап 3.3 | не портирован: в оригинале не используется (только собственный файл); при порте gdrive/onedrive (фаза 6) и job-ов (фаза 8) передачу ошибок между потоками делать через каналы/`CircularByteBuffer`, вернуться при реальном потребителе |
| 32 | `FixedByteArrayOutputStream`, `SinkOutputStream`, `SilenceableOutputStream` | этап 3.3 | не портированы: запись в `&mut [u8]`, `std::io::sink()`, `SilenceableOutputStream` нужен только `SwingFileIconProviderImpl` (Swing-GUI); добавлять под конкретного потребителя |
| 33 | Расхождения `ThroughputLimitInputStream` с Java | этап 3.3 | пустые `read`/`skip` не блокируют при `Some(0)` (Java `read(byte[0])` ждал вечно); `NUL` учитывается (в Java `if (i > 0)` терял `0x00`); окно — монотонная секунда `Instant`, а не календарная; `skip` вычитывает байты в буфер; `set_underlying_input_stream` возвращает прежний поток; `available`/`mark`/`reset`/`close` не портированы (см. #24); расхождения осознанные, фикстура снята только на случаях в пределах квоты |
| 34 | Трейты `File`/`FileSystem` из описания этапа 4.1 | этап 4.1 | не создавались в 4.1: контракт `File` определяется `AbstractFile` (4.2: `File` + `FileHandle`), провайдеры/`FileSystem`-реестр — 4.4 (`FileFactory`, `ProtocolProvider`); в 4.1 реализованы `FileUrl`, `SchemeParser`/`SchemeHandler` и явный `SchemeRegistry` |
| 35 | Windows-ветки `DefaultSchemeParser` (`C:\…`, `\\host\share` → `file://`) не покрыты golden | этап 4.1 | собраны под `cfg(windows)`, golden снят Unix-JVM (`-Duser.home=/home/fixture`); проверить/переснять на Windows-раннере после MVP (см. #16) |
| 36 | Прогон `cargo-fuzz` цели `file_url` | этап 4.1 | цель добавлена в `fuzz/`; прогон выполнен на этапе 4.9 (13,37 млн запусков, чисто), в `cargo test` работают proptest-проверки `tests/properties.rs`; вынести в CI/nightly |
| 37 | `compareTo` у `AbstractFile`/`FileURL` | этап 4.2 | В Java-оригинале отсутствует; порядок путей реализован `java_string_compare`/`FileHandle::compare_paths` (UTF-16 code units, как `String.compareTo`) и покрыт `file/pairs.tsv`; пересмотреть, если появится Comparable-контракт |
| 38 | Отложенные методы `AbstractFile` | этап 4.2 | `getJavaNetURL`/`compat` и иконки не портированы (Java/Swing-специфика; иконки — фаза 11 на `egui`), `getParentArchive` реализован в 5.1 (`File::parent_archive`/`FileHandle::parent_archive`, `mc-archive::ArchiveFile`/`ArchiveEntryFile`), `underlying_file_object` заменён `LocalFile::path()`; утилиты VFS добавлены в 4.8 (`mc_vfs::util`, `mime_types`, `mac_os_system_folder`); `getAncestor*`/`ProxyFile`/`CachedFile` сделаны в 4.4; `MonitoredFile`/`toMonitoredFile` сделаны в 4.5 (`mc-vfs::monitor`, `FileHandle::to_monitored_file`); перегрузки `ls(FileFilter)`/`ls(FilenameFilter)` сделаны в 4.7 как `mc_filter::ls`; `DummyFile` остаётся заглушкой с собственным `resolve_url`/`resolve_canonical` на встроенном реестре; `FileHandle` получил `ancestor`/`top_ancestor`/`ancestor_of` |
| 39 | Windows-контракт `java_hash_code` | этап 4.2 | На Windows путь понижается в регистре, чтобы сохранить `equals => hash` (в Java `FileURL.pathEquals` регистр игнорирует, а `hashCode` — нет); golden снят на Unix; проверить на Windows-раннере (см. #16/#35) |
| 40 | Windows-права `LocalFile` и ACL | этап 4.3 | Модель прав (биты + маска) покрыта golden; в 4.5 добавлены `CHANGEABLE_PERMISSIONS_WINDOWS = 0200`, read-only `changePermission` и `LocalFilePermissions` через `access` под `cfg(windows)`; ACL-провайдеры и `Kernel32` не портированы, проверить на Windows-раннере (см. #16/#35/#39/#48) |
| 41 | `FilePool` (weak-reference кэш экземпляров файлов в `FileFactory`) | этап 4.4 | не портирован: `FileHandle` дёшево клонируется (`Arc`), провайдеры создают новые экземпляры; добавление пула тянет глобальную блокировку в горячий путь — вернуться при профилировании, если identity/повторное создание файлов станет заметным |
| 42 | Разбор пути и оборачивание архивов в `FileFactory` (`ArchiveFormatProvider`, `wrapArchive`, `isArchiveFilename`, кэш промежуточных файлов) | этап 4.4 | выполнено в 5.1: `ArchiveResolver` в `mc-vfs` + `ArchiveRegistry`/`ArchiveFile` в `mc-archive`; `PathTokenizer` обходит сегменты, оборачивает архивы и разрешает записи; кэш промежуточных файлов (`FilePool`) не портирован (#41) |
| 43 | `instantiationParams` (`Map<String,Object>`) в `ProtocolProvider`/`FileFactory` | этап 4.4 | не портированы: в Rust нет type-erased карты параметров; создание файла с особыми атрибутами — метод провайдера или `File::resolve_url` (в 4.5 `LocalFile.children()` строит `LocalFile` напрямую из готового `PathBuf`) |
| 44 | Перегрузки `FileFactory.getFile(...)`, возвращающие `null` при `IOException`, и `deleteOnExit` у `getTemporaryFile` | этап 4.4 | не портированы: ошибки всегда возвращаются как `Result`; удаление временных файлов — явное (в Rust нет хука завершения JVM); при необходимости добавить RAII-удаление временных файлов |
| 45 | Типизированные `getAncestor(Class)`/`hasAncestor(Class)` без наследования | этап 4.4 | реализованы как `ancestor_of::<T>()`/`has_ancestor_of::<T>()` с точным `Any::is::<T>()` (в Java `isAssignableFrom` учитывает подклассы); `getParentArchive` реализован в 5.1 (`File::parent_archive`/`FileHandle::parent_archive`), иконки — фаза 11 |
| 46 | Расхождения `CachedFile` с Java | этап 4.4 | оптимизация `java.io.FileSystem` не портирована (`LocalFile` 4.5 работает поверх `std::fs`, `CachedFile` универсален); `is_file_operation_supported` делегируется проксируемому файлу вместо рефлексии по аннотациям; `getPermissions` кэширует снимок `SimpleFilePermissions`; `getCanonicalFile` идёт через `FileHandle::canonical_file`/`resolve_canonical` с кэшем по локации; при `recurse_instances=false` и `canonical == absolute` возвращается сам `CachedFile`, а не нижележащий файл (см. `crates/mc-vfs/src/proxy.rs`) |
| 47 | `Credentials.equals(null)` для пустых credentials и неиспользуемое поле `AuthException.msg` | этап 4.4 | Java `Credentials.equals(null)` возвращает `isEmpty()`; в Rust `PartialEq` сравнивает только `&Credentials` (пустые credentials равны между собой, но не `None`); `AuthException.with_message` сохраняет сообщение как `getMessage()` (обрезанное поле `msg` в Java нигде не читается) |
| 48 | Windows-ветки `LocalFile`/`UncFile`/мониторинга не проверены на Windows-раннере | этап 4.5 | под `cfg(windows)` написаны корневые диски `C:\`, `MoveFileEx`, `GetDriveType`, hidden-атрибут, `USERPROFILE`, маршрутизация UNC и read-only права; `ReadDirectoryChangesW` не реализован — `LocalMonitoredFile` откатывается на дату; проверить и дописать после MVP (см. #16/#35/#39/#40) |
| 49 | `LocalFile.isSystem()` на Windows всегда `false` | этап 4.5 | на macOS с 4.8 используется `MacOsSystemFolder` (`is_system_path`); `Kernel32`/`FILE_ATTRIBUTE_SYSTEM` не портирован — после MVP; на Windows-раннере проверить вместе с #48 |
| 50 | Состав `LocalFile.getVolumes()` и `volume()` | этап 4.5 | возвращается детерминированный `Vec` без дубликатов (в Java — неупорядоченный `HashSet`); на Linux читается только `/proc/mounts` (FreeBSD `/sbin/mount -p`, диски/UNC-тома Windows не портированы); выбор тома покрыт unit-тестами, golden порядка/состава невозможен из-за окружения и `HashSet`; `add_desktop_entry`/`get_user_home` зависят от `HOME`/`USERPROFILE` |
| 51 | `LocalProtocolProvider` и `UncFile` на Unix | этап 4.5 | `UncFile` платформонезависим по строковой модели `\\host\share\...` (тесты на Unix), но провайдер создаёт его только на Windows (как Java); на Unix `file://server/share` становится `LocalFile` с путём `/share`; проверить на Windows-раннере (#48) |
| 52 | `LocalFile`/`UncFile` потоки без `FileChannel`-interruptibility | этап 4.5 | Java использует NIO `FileChannel` (interruptible), Rust — `std::fs::File` (+ `Seek` для random access); отмена операций ввода-вывода будет через `mc-job` (этап 8) без прерывания блокирующего `read`; `setLength` расширяет файл нулевым байтом с восстановлением позиции, как Java |
| 53 | Платформенные ветки быстрого копирования Linux (`copy_file_range`/`FICLONE`) и Windows (`CopyFileExW`) не проверены на этих ОС | этап 4.6 | написаны под `cfg(target_os = "linux")`/`cfg(windows)` и покрыты Rust-тестами под соответствующую платформу; прогнать на Linux- и Windows-раннерах после MVP (см. #48) |
| 54 | Java-сеттеры фильтров (`setInverted`, `setCaseSensitive`, `setAttribute`, `setFileOperation`) и мутабельный `ChainedFileFilter` (`addFileFilter`/`removeFileFilter`/`getFileFilterIterator`), `FileSet`-перегрузки | этап 4.7 | фильтры `mc-filter` неизменяемы после создания, комбинаторы отдают срез `filters()` и `is_empty()`, пакетные методы работают по `&[FileHandle]`; вернуться при порте `ConfigurableFolderFilter`/`AssociationFactory` (фазы 8/11), если понадобится менять фильтр на лету |
| 55 | Ранняя фильтрация `LocalFile`/`UNCFile.ls(FilenameFilter)` до создания `FileHandle` и отличия `regex`-движка от Java | этап 4.7 | `mc_filter::ls` фильтрует после `children()`; `regex` не поддерживает обратные ссылки/lookaround, Unicode-регистр шире Java `CASE_INSENSITIVE` (ASCII-only), невалидный шаблон — `FilterError`; оптимизацию ранней фильтрации добавить при профилировании листинга с фильтром |
| 56 | Локаль-зависимая сортировка имён (`FileComparator` и ICU `Collator`) | этап 4.8 | в Java `FileComparator` сравнивает имена через `Collator.getInstance(locale)` (TERTIARY), поэтому пунктуация/регистр сортируются иначе, чем `String.compareTo` (например, `20_test` < `201_test` в Java, обратное — в UTF-16); в порте `java_string_compare` + посимвольное Unicode-свёртывание регистра, golden `comparator.tsv` снят на locale-нейтральных именах; вернуться в 11.2 вместе с #8 после выбора Unicode-collation |
| 57 | Не портированные классы `commons-file/util` и `icon`/`compat` | этап 4.8 | `FileMonitor`/`FileChangeListener`/`FileMonitorConstants` — опрос атрибутов с рассылкой слушателям, в оригинале нет потребителей вне класса, а слежение в порте делает `mc-vfs::monitor` + `mc-sys-watch`; `Chmod` — заменён `File::change_permissions`; `C`/`CLibrary` — JNA `statvfs`, заменён `mc-sys-fs::disk_space`; `Kernel32`/`Shell32`/`W32API` — Windows JNA после MVP (#48); `FilePool` — #41; `ResourceLoader` — classpath JVM, ресурсы встраиваются (`include_str!`); `compat` (`CompatURLConnection`/`CompatURLStreamHandler`) — адаптер `java.net.URL`, в Rust не нужен; `icon` (`FileIconProvider`/`IconCache`/`LocalFileIconProvider`/Swing-провайдеры) — Swing `Icon`/`Dimension`, реализовать в GUI-фазе 11 на `egui` |
| 58 | `WindowsFilenameSanitizer` не подключён к `LocalFile.getChild` | этап 4.8 | портирована только функция `sanitize_windows_filename`; Java `LocalFile.getChild` на Windows санитайзит относительный путь — подключить в Windows-ветке `LocalFile`/`FileHandle::get_child` после MVP (вместе с #48) |
| 59 | Пакетный листинг с атрибутами ускорен только на macOS | этап 4.9 | на macOS `LocalFile::children_with_stat` использует `getattrlistbulk(2)`; на Linux/BSD/Windows `mc-sys-fs::list_dir_attrs` опрашивает записи по пути (`read_dir` + `stat`/`access`) — замерить и при необходимости добавить `statx`/`getdents`/`FindFirstFileEx` после MVP (вместе с #48/#53) |
| 60 | `mc-cli` отклоняет пути не в UTF-8 | этап 4.9 | `FileUrl`/`paths::resolve` хранят путь строкой, поэтому аргумент CLI с не-UTF-8 именем и копирование каталога с таким именем дают ошибку; снять после перехода на `OsStr`/байтовые пути |
| 61 | Запись/изменение архивов (`AbstractRWArchiveFile`: `addEntry`/`deleteEntry`/`updateEntry`/`optimizeArchive`, `RWArchiveEntryFile`) | этап 5.1 | в 5.1 портированы только чтение и VFS-обёртки `ArchiveFile`/`ArchiveEntryFile`; запись и изменение появятся в 5.2 вместе с `zip` и `ZipArchiveFile` |
| 62 | Метаданные при распаковке и symlink-ссылки на Windows | этап 5.1 | `extract_archive` пишет содержимое/каталоги/ссылки, но пока не применяет права и дату записей; на Windows создаётся только файловая ссылка (`symlink_file`), каталог-цель не различается; добавить в 5.2 вместе с форматами и проверить на Windows-раннере (#48) |
| 63 | Расхождения `mc-archive` с Java | этап 5.1 | `ArchiveRegistry::wrap_archive` оборачивает только существующий обычный файл (в Java обёртка ленивая и для несуществующего/каталога ведёт себя как обычный файл); `resolve_canonical` архивных файлов/записей возвращает тот же архив/запись без разбора канонической локации; `ArchiveEntry::name("")` возвращает `""` вместо исключения Java `StringIndexOutOfBoundsException`; хеш `ArchiveEntry` снимает все завершающие `/` (в Java `hashCode` не согласован с `equals` на `dir//`) |
| 64 | Встроенные провайдеры форматов и настройка `ArchiveResolver` в приложении/CLI | этап 5.1 | реестр форматов пуст без провайдеров, `ArchiveRegistry::wrap_archive`/`SchemeRegistry::set_archive_resolver` не подключены в `mc-app`/`mc-cli`, а `ArchiveResolver::wrap_archive` не передаёт пароль (`OpenOptions` по умолчанию) — ожидается в 5.2 вместе с zip/tar/gzip/bzip2/xz и интеграционными тестами листинга архивов |
| 65 | Прогон `cargo-fuzz` цели `archive_paths` в CI | этап 5.1 | цель добавлена в `fuzz/` и разово прогнана (1 032 966 запусков за 21 с, чисто); в `cargo test` идут proptest-проверки `crates/mc-archive/tests/properties.rs`; вынести в CI/nightly (см. #14/#36) |
