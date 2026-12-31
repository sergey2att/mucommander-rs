# BUDGETS — бюджеты производительности

Базовые замеры Java-оригинала (этап 0.2) и цели R1 из `AGENTS.md` §2
(`AGENTS.md:37-43`). Пороги Rust фиксируются здесь; методика и команда
воспроизведения — ниже.

## Условия замера

| Параметр | Значение |
|---|---|
| Дата | 2026-12-28 |
| Машина | Apple M4 (arm64), 16 GiB RAM, macOS 27.3 (Darwin 27.3.0), внутренний APFS SSD (`/tmp`) |
| Java | OpenJDK 25.0.2 (Zulu 25.32+21-CA) |
| Gradle | 9.9.3 (wrapper оригинала) |
| Оригинал | `mucommander/mucommander`, HEAD `cb3d4df` (см. `REFERENCE.md` §1) |
| Запуск | `./scripts/bench-java.sh` |

Скрипт клонирует оригинал в `/tmp/mucommander-probe` (если его нет), собирает
его и генерирует `build/runJpms/args.txt` без открытия GUI
(`./gradlew runJpms --args="-h"`), готовит фикстуры в `/tmp/mucommander-bench`,
компилирует `scripts/bench-java/Bench.java` и печатает строки `RESULT ...`.
Параметры — переменные окружения `BENCH_RUNS`, `BENCH_MICRO_RUNS`,
`BENCH_COPY_RUNS`, `BENCH_WARMUPS`, `BENCH_COPY_WARMUPS`,
`BENCH_IDLE_SECONDS`, `BENCH_LIST_FILES`, `BENCH_ZIP_ENTRIES`,
`BENCH_COPY_MIB`; значения по умолчанию — 5/7/5/2/1/5/10 000/10 000/1024.

## Java-оригинал → цель Rust

| Метрика | Java-оригинал (факт) | Цель Rust (R1) |
|---|---:|---:|
| Холодный старт до первого кадра (медиана, прогретый диск) | **906 мс** (медиана 5; 884–940) | ≤ 120 мс |
| RSS в покое | **312,9 МиБ** (медиана 5; 310,9–314,7) | ≤ 40 МБ для CLI (`mc ls --stats`); ≤ 120 МиБ для GUI на macOS (решение владельца, этап 11.1, см. § «Rust: GUI») |
| Листинг 10 000 файлов: `ls()` | **12,7 мс** (медиана 7; 11,9–13,7) | — |
| Листинг 10 000 файлов: `ls()` + атрибуты | **286,5 мс** (медиана 7; 281,0–289,7) | ≤ 40 мс (`readdir` + attrs) |
| Копирование файла 1 GiB | **436,4 мс**, 2346 МиБ/с (медиана 5; 371,6–527,6) | ≥ 90 % скорости `cp` |
| Открытие zip с 10 000 entries | **19,8 мс** (медиана 7; 14,2–21,8) | ≤ 80 мс |
| Отзывчивость UI | не измеряется на 0.2 (нужен GUI-стенд фазы 11) | ≤ 16 мс на действие |
| Размер релизного бинаря | не применимо к Java-оригиналу; замер на этапе 0.4 | ≤ 15 МБ |

## Методика

- **Холодный старт.** Запуск `java @<probe>/build/runJpms/args.txt -p <prefs>` —
  те же JVM-флаги, что у `./gradlew runJpms` (включая `-Xshare:auto`,
  `-XX:+TieredCompilation`, `-XX:TieredStopAtLevel=1`). В `preferences.xml`
  выставлены `log.level=INFO` (для чтения отметки о первом кадре), тема `Native`,
  `check_for_updates_on_startup=false`, обе панели стартуют в пустом каталоге.
  Один прогревающий запуск, затем 5 запусков с новой JVM. Время берётся из
  строки лога `muC UI presented after: N ms`
  (`mucommander-core/src/main/java/com/mucommander/Application.java:502`, после
  `WindowManager.createNewMainFrame()` → `setVisible(true)` в
  `mucommander-core/src/main/java/com/mucommander/ui/main/WindowManager.java:238`);
  `N` — `ManagementFactory.getRuntimeMXBean().getUptime()`, то есть от старта
  JVM. Диск прогрет.
- **RSS в покое.** `ps -o rss= -p <pid>` через 5 с после появления UI, перевод
  KiB → МиБ, медиана 5 запусков. RSS включает JVM и Swing-обвязку целиком.
- **Листинг 10 000 файлов.** Фикстура `/tmp/mucommander-bench/list-10000`:
  10 000 файлов `f00000.dat`…`f09999.dat` размером 0–4095 байт. Харнесс
  вызывает `FileFactory.getFile(dir).ls()` (`list_ls`), затем для каждого
  элемента `isDirectory()`, `isHidden()`, `isSymlink()`, `getSize()` (для
  каталогов пропуск), `getDate()`, `getPermissionsString()` — то, что читает
  таблица файлов (`FileTableModel.prefetchCachedFileAttributes()` /
  `fillCellCache()`), но без `getOwner()`/`getGroup()` (NSS-запросы не входят в
  `readdir` + attrs). 2 прогрева + 7 замеров, медиана.
- **Копирование 1 GiB.** Фикстура `/tmp/mucommander-bench/copy-1024-mib.bin`
  (1 073 741 824 байт из `/dev/urandom`, внутренний APFS SSD). Харнесс вызывает
  `AbstractFile.copyTo(dst)` — это `copyRecursively()` → `getInputStream()` /
  `copyStream()` с буфером `IO_BUFFER_SIZE = 65536` байт; приёмник удаляется
  перед каждым прогоном. 1 прогрев + 5 замеров, медиана; МиБ/с = размер /
  медиана. Page cache прогрет.
- **Открытие zip с 10 000 entries.** Фикстура
  `/tmp/mucommander-bench/entries-10000.zip` (2,0 МиБ): 10 000 DEFLATED-записей
  `dir_XX/file_YYYYY.txt` с payload 71 байт (`java.util.zip.ZipOutputStream`).
  Харнесс на каждом прогоне создаёт новый `ZipArchiveFile` и полностью проходит
  `getEntryIterator()` — разбор центрального каталога
  (`mucommander-format-zip/.../provider/ZipFile.java:856`) и создание
  `ArchiveEntry`. 2 прогрева + 7 замеров, медиана.

## Пороги perf-gate (Rust, этап 0.4)

Машина та же (Apple M4, macOS 27.3). Бинарь — `mc` из `mc-cli` (с этапа 4.9
команды `ls`/`cp`/`mv`/`rm`/`stat`/`find`; `mc ls --stats [PATH]` печатает время
и пиковую RSS операции, формат `key=value`). Baseline — `docs/perf/baseline.tsv`,
отчёт — `docs/perf/report.md`, запуск — `scripts/perf-gate.sh`.

Блок ниже читает скрипт (строки `key=value` между маркерами):

<!-- perf-gate:start -->
```ini
regression_pct=5
startup_ms_max=120
rss_mib_max=40
binary_bytes_max=15728640
deps_max=110
gui_deps_max=230
```
<!-- perf-gate:end -->

| Метрика | Как мерить | Бюджет |
|---|---|---|
| `startup_ms` | `hyperfine --warmup 20 --runs 200 --shell=none --export-json ... 'target/release/mc --version'`, медиана времени | ≤ 120 мс (R1) |
| `binary_size_bytes` | `wc -c < target/release/mc` (release: LTO fat, strip, panic abort) | ≤ 15 МиБ (`15 728 640` Б) |
| `rss_kib` | медиана 5 запусков `mc ls --stats <пустой каталог>`, поле `peak_rss_kib` (`getrusage.ru_maxrss`, `mc-sys-proc`) | ≤ 40 МиБ |
| `deps_crates` (CLI) | `cargo tree -p mc-cli -e normal --prefix none \| sed 's/ (\*)$//' \| grep -v '^[[:space:]]*$' \| sort -u \| wc -l` | ≤ 110 (факт 11.1: 103) |
| `deps_gui_crates` (GUI) | то же с `-p mc-gui` | ≤ 230 (факт 11.14: 225; 11.4: 161; 11.2: 153; 11.1: 139) |
| `bench_<id>_ns` | `median.point_estimate` из `target/criterion/<id>/new/estimates.json` после `cargo bench --workspace` | регрессия ≤ 5 % к baseline |

Правила:

- Регрессия > `regression_pct` против `docs/perf/baseline.tsv` — провал (старт, размер
  бинаря, RSS, каждый criterion-бенч). Абсолютные бюджеты проверяются всегда.
- Baseline обновляется осознанно: `scripts/perf-gate.sh --update-baseline` (бюджеты при
  этом всё равно проверяются); причина изменения фиксируется в журнале этапа.
- Бенчи этапа 0.4 — smoke-заглушка `mc_util/non_blank` (операции `mc-io`/`mc-vfs`
  появятся в фазах 3–4 и будут добавлены в `crates/*/benches/*.rs`).
- Зависимости, добавленные на этапе 0.4: `criterion 0.7` (dev-only,
  `default-features = false`, только `cargo_bench_support` — бенч-харнесс из
  `STAGES.md` 0.4); `libc 0.2` (`default-features = false`, только в `mc-sys-proc` —
  `getrusage` для пиковой RSS в `mc ls --stats`).

Smoke-baseline этапа 0.4 (Apple M4, macOS 27.3, 2026-12-28): старт 1,17 мс
(`hyperfine`, медиана 200), бинарь 319 360 Б (311,9 КиБ), RSS 1 584 КиБ (1,55 МиБ),
бенч `mc_util/non_blank` ≈ 4,8 мкс, normal-зависимостей 5. Полный отчёт —
`docs/perf/report.md`, baseline — `docs/perf/baseline.tsv`.

## Rust: GUI (этап 11.1)

Решение владельца (этап 11.1, зафиксировано в `AGENTS.md` §6 вопрос №1 и
`docs/REFERENCE.md` §11.1): GUI-стек — `egui 0.38.1` + `eframe 0.38.1`,
рендерер `wgpu` (Metal на macOS, Vulkan/GL на Linux; glow не используется —
OpenGL на macOS deprecated). Бюджет RSS для GUI пересмотрен по той же методике
`ps -o rss=` через 5 с после появления окна: **≤ 120 МиБ** вместо 40 МБ у CLI
(обоснование: пустое окно winit 0.30 на этой машине уже 73 МиБ, прототип
eframe+wgpu ~99 МиБ, Java-оригинал 312,9 МиБ). Бюджеты старта (≤ 120 мс) и
размера бинаря (≤ 15 МиБ) для GUI сохраняются.

Черновые замеры прототипов (та же машина, release LTO fat/strip, не DoD):
eframe+wgpu — старт ~127 мс (spawn→pass ~136 мс), RSS ~99 МиБ, бинарь 6,5 МиБ,
188 крейтов; eframe+glow — 137 мс, 101 МиБ, 3,8 МиБ, 155; iced 0.14 — 122 мс,
82 МиБ, 4,4 МиБ, 184; slint 1.19 — 75 мс, 87 МиБ, 7,2 МиБ, 317.

Замер этапа 11.1 (дата 2026-12-29, Apple M4, macOS 27.3, release-бинарь
`target/release/mc-gui`, команда `scripts/bench-gui.sh 5`, один прогрев + 5
запусков, медиана):

| Метрика | Факт (этап 11.1) | Бюджет GUI | Как мерить |
|---|---:|---:|---|
| Холодный старт до первого кадра | **117,0 мс** (прогоны 115,9 / 117,6 / 119,7 / 126,6 / 117,2); повторный прогон после переименования крейта — **120,4 мс** (на границе бюджета) | ≤ 120 мс | метка `first frame elapsed_ms=N` (`tracing`, stderr) — от начала `main()` до первого прохода UI (включает создание окна, wgpu-адаптера/устройства и первого кадра); `scripts/bench-gui.sh` |
| RSS в покое (GUI, macOS) | **97,67 МиБ** (100 016 КиБ; прогоны 97,3–99,2 МиБ); повторный прогон — **97,50 МиБ** (99 840 КиБ) | ≤ 120 МиБ | `ps -o rss= -p <pid>` через 5 с после метки первого кадра, тот же процесс; `scripts/bench-gui.sh` |
| Размер релизного бинаря | **6 438 144 Б** (6,14 МиБ) | ≤ 15 МиБ (15 728 640 Б) | `wc -c target/release/mc-gui` (LTO fat, strip, panic=abort) |
| Normal-зависимостей `mc-gui` | **225** (11.14 — 225; 11.4 — 161; 11.1 — 139; `mc-cli` — 103) | ≤ 230 (`gui_deps_max`, см. примечание) | `cargo tree -p mc-gui -e normal --prefix none \| sed 's/ (\*)$//' \| sort -u \| wc -l` |

Примечания:
- Метрика старта измеряется внутри процесса (как Java `RuntimeMXBean.getUptime`
  в этапе 0.2), без времени `exec`/`dyld`; первый проход UI — до фактической
  отрисовки кадров GPU (как `setVisible(true)` в Java-замере).
- Бюджет `deps_crates` обновлён на этапе 11.1 (решение владельца): порог 40 из
  этапа 0.4 устарел (baseline 21; фактически `mc-cli` — 103, `mc-gui` — 139,
  workspace целиком — 226). Теперь счётчик раздельный: `deps_max=110` для
  `mc-cli` и `gui_deps_max=230` для `mc-gui` (запас ~5–8 % на патч-обновления;
  новые зависимости — только с обоснованием, порог пересматривается явно).
  `scripts/perf-gate.sh` считает оба счётчика через `cargo tree -p <crate>`,
  baseline обновлён 2026-12-29 (`--update-baseline`): `deps_crates` 21 → 103,
  добавлен `deps_gui_crates` 139; заодно освежены устаревшие с этапа 4.9
  startup/RSS/бинарник/бенчи (CLI `mc` 6 852 352 Б, RSS 2 288 КиБ;
  `bench_mc_vfs_local_copy_1gib_buffered` 736 мс против 669 мс в старом
  baseline — см. `docs/BACKLOG.md` #89).
- Зависимости GUI: `egui`/`eframe` 0.38.1 с `default-features = false`, фичи
  `wgpu`, `default_fonts` (+ `x11`/`wayland` только под Linux), `thiserror 2`,
  `tracing 0.1`, `tracing-subscriber 0.3` (`fmt`,`std` — инициализация логов и
  метка первого кадра). `clipboard`, `accesskit`, `system_fonts`, `links`,
  `persistence` выключены (обоснование — `docs/BACKLOG.md` #83).
- Шрифты `egui` (`epaint_default_fonts`: Ubuntu/NotoEmoji/Hack) — открытые
  (OFL-1.1, Ubuntu-font-1.0); лицензии добавлены в `deny.toml`. SF Pro не
  бандлится (лицензия Apple); выбор открытого шрифта/встраивание — этап 11.9.

## Rust: файловая таблица (этап 11.2)

Замеры на той же машине (Apple M4, macOS 27.3), release-профиль; criterion-бенчмарк
`crates/mc-gui/benches/file_table.rs` (входит в `cargo bench --workspace`):

| Метрика | Факт (этап 11.2) | Бюджет |
|---|---:|---:|
| `file_table_load_10k` — листинг 10 000 файлов + форматирование ячеек + сортировка | **19,26 мс** (медиана; 19,02–19,61 мс) | ≤ 40 мс (листинг `readdir` + attrs, R1) |
| `file_table_frame_10k` — headless-кадр таблицы с 10 000 строками (виртуализация: ~25 видимых строк) | **20,6 мкс** (медиана; 20,60–20,67 мкс) | ≤ 16 мс на действие (R1, отзывчивость UI) |

GUI-бинарь после этапа 11.2 (`scripts/bench-gui.sh 5`, один прогрев + 5 запусков):
холодный старт до первого кадра — **118,7 мс** (113,4–128,9 мс; бюджет ≤ 120 мс),
RSS в покое — **98,73 МиБ** (101 104 КиБ; бюджет ≤ 120 МиБ), размер — **7 728 256 Б**
(7,37 МиБ; бюджет ≤ 15 МиБ). 14 новых normal-пакетов `mc-gui` (12 workspace-крейтов
VFS/текста/переводчика/настроек + `tinyvec`, `unicode-normalization` через `mc-io`);
`thiserror` убран из прямых зависимостей (остаётся транзитивно в egui/wgpu);
`criterion` и `mc-testkit` — dev-only. Порог `gui_deps_max` поднят с 150 до 160
(факт 153, запас ~5 %); архивы/протоколы в GUI не подключены — их пакеты в граф не
входят (см. `docs/BACKLOG.md` #90–#91). Baseline `docs/perf/baseline.tsv` дополнен
двумя ключами `bench_mc_gui_*` и `deps_gui_crates=153`.

## Rust: иконки и шрифт таблицы (этап 11.3)

Замеры на той же машине (Apple M4, macOS 27.3, 2026-12-30), release-профиль,
criterion `crates/mc-gui/benches/file_table.rs` (те же бенчи, что в 11.2):

| Метрика | Факт (этап 11.3) | Бюджет |
|---|---:|---:|
| `file_table_load_10k` — листинг 10 000 файлов + иконки из расширений + форматирование + сортировка | **18,63 мс** (baseline perf-gate; было 19,11 мс) | ≤ 40 мс (R1) |
| `file_table_frame_10k` — headless-кадр таблицы с 10 000 строками (иконки-текстуры, ~25 видимых строк) | **21,2 мкс** (было 20,6 мкс) | ≤ 16 мс на действие (R1) |

GUI-бинарь после этапа 11.3 (`scripts/bench-gui.sh 5`, один прогрев + 5 запусков):
холодный старт до первого кадра — **118,9 мс** (114,1–122,7 мс; бюджет ≤ 120 мс),
RSS в покое — **98,67 МиБ** (101 040 КиБ; ≤ 120 МиБ), размер — **7 794 384 Б**
(7,43 МиБ; ≤ 15 МиБ; +66 КиБ к 11.2 — встроенные 44 PNG-иконки + код).
`deps_gui_crates` не изменился — 153: `image 0.25` (`default-features = false`,
`png`) уже входит в дерево `eframe` (иконки декодируются лениво и кэшируются на
сессию). Реальная метрика авто-ширины колонок считается через `egui::Fonts`
(`set_text_measurer`), а не эвристикой `chars * 7 px`; `file_table.icon_scale`
масштабирует иконки и колонку-иконку (`16 * scale`).

## Rust: адресная строка и история (этап 11.4)

Замеры на той же машине (Apple M4, macOS 27.3), release-профиль; criterion
`crates/mc-gui/benches/file_table.rs`:

| Метрика | Факт (этап 11.4) | Бюджет |
|---|---:|---:|
| `file_table_load_10k` | **19,23 мс** | ≤ 40 мс (R1) |
| `file_table_frame_10k` | **21,0 мкс** | ≤ 16 мс на действие (R1) |

GUI-бинарь после этапа 11.4 (`scripts/bench-gui.sh 5`, один прогрев + 5 запусков):
холодный старт до первого кадра — **126,6 мс** (122,4–133,1 мс; **выше бюджета
≤ 120 мс**, в 11.3 было 118,9 мс; повтор — 126,2 мс), RSS в покое — **99,42 МиБ**
(101 808 КиБ; ≤ 120 МиБ), размер — **8 108 416 Б** (7,73 МиБ; ≤ 15 МиБ).
`deps_gui_crates` — **161** (было 153): добавлена прямая зависимость `mc-core`
(workspace-крейт, внешних пакетов нет; см. `docs/BACKLOG.md` #93); порог
`gui_deps_max` поднят 160 → 170. `scripts/perf-gate.sh --update-baseline` PASS.
Этап 11.6: `deps_gui_crates` — **163** (+`mc-command`, `mc-process`, оба
workspace-крейта, внешних пакетов нет); горячий путь листинга/рендера не
менялся, порог ≤ 170 оставлен.

## Rust: диалоги упаковки/распаковки архивов (этап 11.14)

Подключение `mc-archive` к `mc-gui` (архивы в VFS-резолвере, `PackDialog`/
`UnpackDialog`, `pack_files`/`extract_archive_with`) добавило **55 normal-пакетов**
(`zip`, `tar`, `flate2` уже были в дереве через `mc-cli`; новые — `sevenz-rust2`,
`unrar-rs`, `bzip2`, `lzma-rust2`, `ppmd-rust`, `rayon`, `serde`, `nix` и др.),
`deps_gui_crates` 170 → **225**. Порог `gui_deps_max` поднят 170 → **230** (запас
~2 %); пересмотреть при фазах 6–7 (сетевые протоколы). Baseline
`docs/perf/baseline.tsv`: `deps_gui_crates` = 225. Горячий путь листинга/рендера
не менялся (архивы оборачиваются только в `SchemeRegistry::get_file` для путей с
расширением архива; `FileTable` грузит `children()` локального провайдера как
раньше), новых criterion-метрик нет.

## Rust: копирование (этап 4.6)

Замеры на той же машине (Apple M4, macOS 27.3, APFS SSD, `/tmp`), дата
2026-12-28. Быстрые пути и fallback меряются criterion-бенчмарком
`crates/mc-vfs-local/benches/copy.rs` (входит в `scripts/perf-gate.sh` и
`docs/perf/baseline.tsv`):

| Сценарий | Rust (медиана) | `cp`/Java для сравнения |
|---|---:|---:|
| Копирование 1 GiB, `CopyStrategy::Auto` (реф-линк `clonefile`) | **0,181 мс** (≈5,4 ТиБ/с, данные не копируются) | `cp` ≈0,53 с; Java `AbstractFile.copyTo` 436,4 мс |
| Копирование 1 GiB, `CopyStrategy::Buffered` (fallback 128 КиБ) | **656,5 мс** (criterion, устойчивый режим; ≈1 560 МиБ/с) | короткий прогон 374–447 мс ≈ Java 373–436 мс (см. 4.9) |
| 10 000 мелких файлов, `Auto` (`fcopyfile`; с 4.9 — буфер, см. ниже) | **770,0 мс** | `cp` ≈1,66 с |
| 10 000 мелких файлов, `Buffered` | **568,5 мс** | `cp` ≈1,66 с |

- `cp` измерен `/usr/bin/time -p cp` на 1 GiB (3 прогона: 0,57/0,53/0,52 с,
  медиана ≈0,53 с) и на 10 000 файлах (`cp src/* dst/`, 3 прогона:
  1,67/1,66/1,65 с, медиана ≈1,66 с). Java-число 1 GiB — из этапа 0.2
  (`docs/perf/BUDGETS.md` выше); отдельного Java-замера 10 000 мелких файлов
  не делалось.
- `Auto` на 1 GiB использует реф-линк (`clonefile`): бюджет R1 «≥ 90 %
  скорости `cp`» перевыполнен; буферный fallback в criterion (устойчивый
  режим: прогрев 3 с и 10 копий подряд) показывает 656,5 мс, тогда как на
  коротком прогоне release-примера он даёт 374–447 мс — столько же, сколько
  Java `Bench copy` (373–436 мс, см. раздел 4.9). Включается только при
  отказе реф-линка и системного копирования (на Linux — `copy_file_range`,
  на Windows — `CopyFileEx`).
- На 10 000 мелких файлов реф-линк с временным файлом и переименованием
  оказался медленнее потока (1 948 мс в первом прогоне), поэтому
  `CopyStrategy::Auto` пробует реф-линк только для файлов ≥ 1 МиБ
  (`mc-vfs-local::copy::REFLINK_MIN_SIZE`); мелкие файлы идут через
  `fcopyfile` или буфер (в 4.9 `fcopyfile` на macOS удалён — см. раздел 4.9).
- С 4.9 `fcopyfile(3)` на macOS не используется: на внешнем APFS-томе он
  оказался в десятки раз медленнее буферного цикла, а на 10 000 мелких файлах
  внутреннего SSD проигрывал буферу; актуальные замеры — в разделе 4.9.

## Rust: приёмка VFS (этап 4.9)

Замеры на той же машине (Apple M4, macOS 27.3, внутренний APFS SSD, `/tmp`),
дата 2026-12-28. Criterion-бенчмарки входят в `scripts/perf-gate.sh` и
`docs/perf/baseline.tsv`; CLI-замеры — на release-бинаре `mc` по фикстурам
этапа 0.2 (`/tmp/mucommander-bench/list-10000`, `copy-1024-mib.bin`).

| Сценарий | Rust (медиана) | Java / `cp` для сравнения | Бюджет R1 |
|---|---:|---:|---|
| Листинг 10 000 файлов: `children()` (только `readdir`) | **5,44 мс** (criterion) | Java `ls()` 12,7 мс | — |
| Листинг 10 000 файлов: `children_with_stat()` (`getattrlistbulk`) | **7,48 мс** (criterion); **9,88 мс** (`mc ls --stats`, 5 прогретых запусков) | Java `ls()` + атрибуты 286,5 мс | ≤ 40 мс — выполнено |
| То же с поштучным `stat`/`access` на запись (для сравнения) | **288,1 мс** (criterion) | Java 286,5 мс | — |
| Копирование 1 GiB, `CopyStrategy::Auto` (реф-линк `clonefile`) | **0,185 мс** (criterion); `mc cp --stats` 0,28–0,45 мс (медиана 0,34 мс), процесс целиком 2,1 мс (`hyperfine`) | `cp` 1,39 с; Java `AbstractFile.copyTo` 436,4 мс | ≥ 90 % скорости `cp` — выполнено |
| Копирование 1 GiB, `CopyStrategy::Buffered` (fallback 128 КиБ) | **669,1 мс** (criterion, устойчивый режим; короткий прогон 374–447 мс) | Java `Bench copy` 373–436 мс; `cp` 1,39 с (тот же момент) | fallback |
| 10 000 мелких файлов, `Auto` / `Buffered` | **611,5 / 582,8 мс** | `cp` ≈1,66 с (замер 4.6) | — |

- `mc ls --stats /tmp/mucommander-bench/list-10000` (пять прогретых запусков:
  9,674 / 9,726 / 9,878 / 10,008 / 10,288 мс; `entries=10000`); первый запуск без
  прогрева метаданных — 41,4 мс, поэтому, как и в методике Java (2 прогрева + 7
  замеров) и criterion, числа снимаются после прогрева.
- `mc cp --stats` на 1 GiB: `method=Reflink`, `bytes=1073741824`; `/bin/cp` на
  той же паре — 1,38–1,39 с (3 прогона), в этапе 4.6 было ≈0,53 с (текущий
  замер снят при фоновой нагрузке ~2,5, но оба раза путь `Auto` с реф-линком
  быстрее на три порядка).
- `Buffered` в criterion (669,1 мс) — устойчивый режим: 3 с прогрева и 10
  копий подряд, упирается в writeback APFS. На коротком прогоне release-
  примера `copy_file` (5 копий) — 374–447 мс; Java `Bench copy` в том же
  сеансе — 373–436 мс (20 прогонов — медиана 433 мс), то есть реализация
  паритетна Java. Сравнивать criterion-число с Java 436,4 мс из этапа 0.2
  как «Rust медленнее» нельзя — это разные методики. Fallback включается
  только при отказе реф-линка.
- На macOS шаг системного копирования `fcopyfile(3)` удалён (`fcopyfile_data`,
  `CopyMethod::Fcopyfile`): на внешнем APFS-томе 256 МиБ через `fcopyfile`
  заняли 35–46 с против 0,27 с буферного цикла, а на внутреннем SSD 10 000
  мелких файлов с `fcopyfile` — 787 мс против 611,5 мс после удаления. На
  Linux/Windows остаются `copy_file_range`/`CopyFileEx`.
- Baseline обновлён (`scripts/perf-gate.sh --update-baseline`): старт 1,31 мс,
  бинарь 1 661 472 Б, RSS 2 000 КиБ, `deps_crates` 21, новые бенчи
  `list_dir_10k_with_stat` и `list_dir_10k_stat_per_file`.

## Воспроизведение

```bash
./scripts/bench-java.sh
```

Фактический вывод (финальный прогон):

```text
# muCommander Java original baseline
probe_commit=cb3d4df
java=openjdk version "25.0.2" 2026-01-20 LTS
host=Darwin 27.3.0 arm64
cpu=Apple M4
RUNS=5 MICRO_RUNS=7 COPY_RUNS=5 WARMUPS=2 COPY_WARMUPS=1 IDLE_SECONDS=5
RESULT startup_to_ui_ms median=906 min=884 max=940 runs=5
RESULT rss_idle_mib median=312.9 min=310.9 max=314.7 runs=5
RESULT list_ls_10k_ms median=12.719 min=11.866 max=13.682 runs=7 count=10000
RESULT list_attrs_10k_ms median=286.481 min=281.027 max=289.667 runs=7 count=10000
RESULT copy_file_ms median=436.428 min=371.576 max=527.576 runs=5 size_bytes=1073741824 mib_per_s=2346.3
RESULT zip_open_10k_ms median=19.757 min=14.181 max=21.831 runs=7 entries=10000
```

## Ограничения

- Числа сняты на одной машине (Apple M4, macOS 27.3, JDK 25); на другом
  железе/JDK их нужно перемерять тем же скриптом.
- GUI-замер требует активной графической сессии macOS; без неё скрипт падает с
  хвостом лога приложения.
- Оригинал собирается под текущий JDK. При смене JDK скрипт удаляет build-артефакты
  probe (`gradle clean`): инкрементальная сборка оригинала ломается на старом
  `module-info.class` в каталоге классов.
- Цели R1 в таблице не пересматривались; их изменение — только через `AGENTS.md`.


### Этап 11.9 (темы и шрифты, 2026-12-31)

- Release-бинарь `target/release/mc-gui`: **10 374 896 Б (9,89 МиБ)** при бюджете ≤ 15 МиБ
  (в 11.1 — 6,44 МиБ; прирост в основном за счёт встроенных `Inter-Regular.ttf`/
  `Inter-Bold.ttf`, ~0,8 МиБ, и кода тем).
- `file_table_frame_10k`: **22,78 мкс** (до этапа 22,3–23,1 мкс, `cargo bench -p mc-gui
  --bench file_table`), `file_table_load_10k`: 19,2 мс — регрессии горячего пути нет.
- `deps_gui_crates` = **170** при пороге `gui_deps_max = 170` (новых внешних пакетов
  нет, добавлена прямая workspace-зависимость `mc-runtime`); порог впритык —
  пересмотреть при следующем добавлении зависимости.

### Этап 11.10 (drag-and-drop, 2026-12-31)

- Release-бинарь `target/release/mc-gui`: **10 457 984 Б (9,97 МиБ)** при бюджете ≤ 15 МиБ
  (в 11.9 — 9,89 МиБ; прирост за счёт `dnd.rs` и интеграции в `app.rs`/`table_view.rs`).
- `deps_gui_crates` = **170** при пороге `gui_deps_max = 170`: новых пакетов нет
  (добавлена только прямая workspace-зависимость `mc-job`, уже транзитивно входившая в
  дерево через `mc-core`); порог по-прежнему впритык — пересмотреть при следующем
  добавлении зависимости.
- Горячий путь: `file_table_frame_10k` — **22,67 мкс** (в 11.9 22,78 мкс;
  изменение −0,67 %, в пределах шума), `file_table_load_10k` — **18,45 мс** (18,3–18,5;
  в 11.9 19,2 мс) — регрессии нет.
