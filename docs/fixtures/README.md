# Fixtures — эталонные данные из Java-оригинала

Каталог хранит golden-фикстуры для сверки Rust-порта с оригинальным Java
muCommander (`mucommander/mucommander`, коммит `cb3d4dfb083a5f681e3e3d93f9680c7db78f4ddc`).
Формат — UTF-8 TSV; строки-комментарии начинаются с `#`, первая строка после
комментариев — заголовок колонок.

## Как обновлять

1. Входные спецификации правятся вручную и коммитятся:
   - `listing/tree.tsv` — дерево каталога для `listing`, `filters` и `local`;
   - `canonizer/cases.tsv` — входные строки для `DefaultPathCanonizer`;
   - `url/cases.tsv`, `url/codec_cases.tsv` — входные локации для `FileURL`
     и строки для `URLEncoder`/`URLDecoder`;
   - `file/cases.tsv` — входные локации/пары/имена для `AbstractFile`/`DummyFile`
     (`kind` = `file`/`pair`/`extension`);
   - `archives/spec.tsv` — записи, из которых собираются `sample.zip` и `sample.tar`;
   - `archives/lst-cases/basic.lst` — шаблон LST-списка, первая строка `<BASE>/`
     заменяется временным базовым каталогом;
   - `prefs/legacy_preferences.xml` — входной `preferences.xml` со старыми плоскими
     ключами и неизвестными переменными для фикстур миграции/записи `prefs`;
   - `command/associations.xml`, `command/commands.yaml`,
     `command/commands-legacy.xml` — входы фикстур `mc-command` (XML ассоциаций,
     YAML/XML команд);
   - `os-linux/cases.tsv` — сценарии `env`/`scripts` для детекторов и
     регистрации команд `os-linux` (каждый сценарий запускает дочернюю JVM с
     чистым `PATH`/окружением; `scripts` — исполняемые заглушки команд);
   - `os-macos/cases.tsv` — сценарии `dscl` (`dscl_output`/`dscl_exit`) для
     адаптера `os-macos` (дочерняя JVM с фейковым `dscl` в `PATH`; остальные
     сценарии `os-macos` — `duti`/`mdfind`/`osascript` — заданы в
     `Fixtures.java`).
   - у фикстур `process/`, `job/`, `text/` и `core/` входных файлов нет —
     случаи заданы в `scripts/gen-fixtures/Fixtures.java` (`generateProcess`,
     `generateJob`, `generateText`, `generateLocation`); в
     `core/workable_folder.tsv` и `core/local_history.tsv` временный каталог
     заменён плейсхолдером `<TMP>`; `os-linux` генерируется `generateOsLinux`
     (дочерние JVM `oslinux-probe`/`oslinux-trash`, временный путь в
     `trash.tsv` заменён `<HOME>`/`<WORK>`, дата — `<DATE>`); `os-macos`
     генерируется `generateOsMacos` (дочерние JVM
     `osmacos-adapter`/`osmacos-openwith`/`osmacos-trash`/`osmacos-comment`,
     фейковые `dscl`/`user-shell`/`duti`/`mdfind`/`osascript` в `PATH`) —
     только на macOS-хосте: Java-оригинал проверяет `OsFamily.MAC_OS`, иначе
     `scripts/gen-fixtures.sh` пропускает генерацию `os-macos`.
2. Остальные файлы перезаписываются генератором:
   ```bash
   ./scripts/gen-fixtures.sh
   ```
   Скрипт использует клон оригинала в `/tmp/mucommander-probe` (или
   `MUCOMMANDER_PROBE`), при отсутствии `build/runJpms/args.txt` собирает его
   через Gradle (`./gradlew runJpms --args="-h"`), компилирует
   `scripts/gen-fixtures/Fixtures.java` против классов оригинала и печатает
   `[gen-fixtures] ...` в stderr. Нужен JDK 17+; для первой сборки — сеть
   (зависимости Gradle).
3. Проверить: `cargo test --workspace` (пример в
   `crates/mc-util/tests/listing_fixture.rs` сверяет `listing` побайтово) и
   закоммитить изменения. Бинарные `archives/sample.zip` и `sample.tar`
   детерминированы: повторный запуск генератора не меняет их SHA-256.

В заголовке каждого golden-файла пишется коммит оригинала (`# source: muCommander @ ...`)
и имя классов, с которых снят вывод. При смене закреплённого коммита эти строки
обновятся вместе с данными — это ожидаемо.

## Состав

### `listing/`

- `tree.tsv` — вход: `path`, `kind` (`dir`/`file`/`symlink`), `mode` (octal),
  `mtime_ms` (`-` для symlink — дата берётся у цели, как в `File.lastModified`),
  `content_or_target` (`-` = пустой файл, иначе UTF-8 содержимое или цель symlink).
- `listing.tsv` — вывод `LocalFile.ls()` + атрибуты `AbstractFile`
  (`isDirectory`, `isSymlink`, `isHidden`, `exists`, `getSize`, `getDate`,
  `getPermissionsString`, `getPermissions().getIntValue()/getMask()`).
  Строки отсортированы по `name` в порядке Java `String.compareTo` (UTF-16 code units).
  Нормализации: для каталогов `size = -` (размер каталога зависит от ФС),
  владелец/группа не записываются (зависят от UID), дата symlink — целевого файла.
  На Unix `LocalFilePermissions` отдаёт только пользовательские биты (маска `0700`),
  поэтому `perms` — 4 символа (`-rw-`, `lrwx`, `drwx`, `----`), а `perm_int`/`perm_mask`
  записаны octal с ведущим нулём.

Пример-потребитель: `crates/mc-util/tests/listing_fixture.rs` строит то же дерево
через `std::fs`, повторяет семантику `LocalFile` и сравнивает результат с
`listing.tsv` побайтово.

### `local/`

Снято с `com.mucommander.commons.file.protocol.local.LocalFile` (режим `local`
в `Fixtures.java`; дерево строится из `listing/tree.tsv` в `<TMP>/root`,
временные префиксы нормализованы токенами `<ROOT>`/`<TMP>`):

- `local.tsv` — методы `LocalFile` для корня `.` и всех путей дерева:
  `path`, `name`, `absolute_path`, `absolute_path_no_append`,
  `canonical_path` (разыменование симлинков), `separator`, `is_root`,
  `is_browsable`, `is_archive`, `is_system`, `can_read`, `is_hidden`,
  `is_directory`, `is_symlink`, `perm_int`, `perm_mask`, `perms`,
  `changeable_mask`, `exists`, `parent_absolute` (`<TMP>/` для корня, `-` для
  файловой системы), `root_url` (`file://localhost/`).
- `permissions_ops.tsv` — эффект `LocalFile.changePermission(access, type,
  enabled)` на POSIX-режим: 8 кейсов (`write_off/on`, `read_off/on`,
  `exec_on/off`, `GROUP`/`OTHER` → `err`), режим сбрасывается в `0644` перед
  каждым кейсом; колонки `case_id`, `access`, `type`, `enabled`, `status`,
  `mode`.

Потребитель: `crates/mc-vfs-local/tests/local_fixture.rs` (сверяет
`local.tsv`, `permissions_ops.tsv` и `listing/listing.tsv` через
`LocalFile.children()`; в Rust-тесте токены подставляются теми же заменами
канонического/исходного пути).

### `filters/`

- `results.tsv` — снятые с оригинальных классов `com.mucommander.commons.file.filter`
  результаты (`case_id`, `filter`, `accepted`). Accepted — имена через `|` в порядке
  `listing.tsv`; `-` — пусто. `<ROOT>` в описаниях path-фильтров заменяет абсолютный
  путь временного каталога, от которого строились `PathGenerator`-значения.
  Потребитель: `crates/mc-filter/tests/filter_fixture.rs`.

### `util/`

Снято с `com.mucommander.commons.file.util.*`,
`com.mucommander.commons.file.MimeTypes` и `MacOsSystemFolder` (режим `util`
в `Fixtures.java`; JVM запускается с `-Dos.name="Mac OS X"
-Duser.home=/Users/fixture -Duser.language=en -Duser.country=US`):

- `path_utils.tsv` — результаты `PathUtils`: `removeLeadingSeparator`/
  `removeTrailingSeparator` (с перегрузкой по разделителю), `pathEquals`
  (включая `null`), `getPathHashCode`, `removeLeadingFragments`, `getDepth`.
  Колонки `case_id operation a b separator count result`; `null` — `-`,
  пустая строка — `<empty>`, экранирование `\\`, `\t`, `\n`, `\r`.
  Потребитель: `crates/mc-vfs/src/util/fixture_tests.rs`.
- `path_tokenizer.tsv` — `PathTokenizer` в прямом и обратном порядке:
  `case_id path separators reverse initial_last_separator
  initial_current_path tokens`; `tokens` — последовательность
  `имя|lastSeparator|currentPath`, склеенная через `;`. Потребитель тот же.
- `mime_types.tsv` — `MimeTypes.getMimeType` по встроенной таблице
  `mime.types` (`case_id name is_directory mime_type`, расширения в верхнем
  регистре, каталоги, файлы без расширения/с неизвестным расширением).
  Потребитель тот же.
- `macos_system_folders.tsv` — список путей `MacOsSystemFolder` (все элементы
  enum, снятые рефлексией, `source=enum`) и дополнительные пробы
  (`source=extra`, включая завершающие разделители и не-системные пути);
  `user.home=/Users/fixture`. Потребитель тот же.
- `comparator.tsv` — порядок сортировки фиксированного набора из 11 файлов
  (`FileComparator`, `Locale.US`): все критерии, направления
  `ascending`/`descending`, `directoriesFirst`, режимы `NATURAL`/
  `LEXICOGRAPHIC`, пользовательская функция имени. Набор имён подобран так,
  чтобы ICU-collation Java и `java_string_compare` Rust давали одинаковый
  порядок (см. бэклог STAGES #56); `order` — имена через `|`.
  Потребитель тот же.
- `resolve.tsv` — `PathUtils.resolveDestination` на дереве
  `<ROOT>/folder/{sub/, existing.txt, archive.zip}` (временный каталог
  нормализован токенами `<ROOT>`/`<TMP>`): абсолютные и относительные пути,
  `.`/`..`/пустой путь, существующие каталог/файл, новый файл, несуществующий
  родитель, путь без базового каталога, `parent`-аргумент, завершающий
  разделитель. Колонки `case_id input base parent status type dest folder`.
  Потребитель: `crates/mc-vfs-local/tests/util_fixture.rs` (строит то же
  дерево через `LocalFile`).

### `canonizer/`

- `cases.tsv` — вход: `case_id`, `separator`, `tilde_replacement` (`-` = `null`), `input`.
- `canonizer.tsv` — вывод `DefaultPathCanonizer.canonize` для каждого случая
  (те же колонки + `output`; пустой вывод — пустое поле).
  Потребитель: `crates/mc-vfs/tests/url_fixture.rs`.

### `url/`

Снято с `com.mucommander.commons.file.FileURL`/`SchemeHandler` и
`java.net.URLEncoder`/`URLDecoder` (режим `url` в `Fixtures.java`; JVM
запускается с `-Duser.home=/home/fixture` на Unix, чтобы `~`-пути были
детерминированы):

- `cases.tsv` — вход: `case_id`, `location` (65 кейсов: все встроенные схемы,
  credentials и percent-кодирование, порты, локальные/`~`/UNC-пути, ошибки).
- `urls.tsv` — результат `FileURL.getFileURL`: `case_id`, `input`, `status`
  (`ok`/`err`), а для `ok` — `scheme`, `host`, `port`, `path`, `filename`,
  `query`, `login`, `password`, `auth`, `standard_port`, `path_separator`,
  `guest_login`, `guest_password`, `to_string`, `to_string_credentials`,
  `to_string_masked`, `parent`, `realm`. `null` — `-`, пустая строка —
  `<empty>`, экранирование `\\`, `\t`, `\n`, `\r`; у `err`-строк 3 колонки.
- `codec_cases.tsv` — вход: `case_id`, `operation` (`encode`/`decode`), `input`.
- `codec.tsv` — результат `URLEncoder.encode`/`URLDecoder.decode` (UTF-8):
  `case_id`, `operation`, `input`, `status`, `result` (24 кейса, включая
  невалидные escape-последовательности и битый UTF-8).

Потребитель: `crates/mc-vfs/tests/url_fixture.rs`.

### `file/`

Снято с `com.mucommander.commons.file.DummyFile`/`AbstractFile` (режим `file`
в `Fixtures.java`; JVM запускается с
`-Duser.language=en -Duser.country=US -Duser.home=/home/fixture`):

- `cases.tsv` — вход: `case_id`, `kind`, `a`, `b`, `props`;
  `kind=file` — локация `a` и properties `props` (`k=v,…` или `-`);
  `kind=pair` — локации `a`/`b` и properties `left;right`;
  `kind=extension` — имя файла `a` (`<empty>` = пустая строка).
- `methods.tsv` — вывод свойств `AbstractFile` над `DummyFile`: `case_id`,
  `input`, `props`, `name`, `extension`, `base_name`,
  `name_without_extension`, `absolute_path`, `canonical_path`, `path`,
  `absolute_path_append`, `absolute_path_no_append`, `canonical_path_append`,
  `canonical_path_no_append`, `separator`, `hidden`, `can_read`, `is_root`,
  `is_browsable`, `to_string`, `hash_code` (точный Java `hashCode`).
- `pairs.tsv` — `equals`/`equalsCanonical`/`hash_equal` и знаки
  `String.compareTo` (имена/абсолютный/канонический путь) для пар файлов,
  включая credentials, properties, регистр схемы/host, стандартный порт,
  завершающий разделитель и не-BMP Unicode.
- `extensions.tsv` — `AbstractFile.getExtension(String)` для имён файлов
  (точка, скрытые файлы, несколько точек, Unicode, пустое имя).
- `permissions.tsv` — `PermissionBits`/`SimpleFilePermissions`/
  `AbstractFile.getPermissionsString`: 688 строк — все 512 значений прав с
  полной маской, 9 масок × 16 значений и типы `dir`/`symlink` с масками
  (включая Windows-подобную `0200`): колонки `case_id permissions mask kind
  int_value mask_int_value bits permissions_string`; `bits` — 9 битов в порядке
  `PermissionAccess.values()` × `PermissionType.values()`.
- `pad_permissions.tsv` — `SimpleFilePermissions.padPermissions` для 10
  комбинаций source/default (значения и маски в octal, результат и
  целочисленная перегрузка в decimal): колонки `case_id source_permissions
  source_mask default_permissions default_mask padded_int padded_mask
  int_overload`.
- `attributes.tsv` — `SimpleFileAttributes`: default, сеттеры, конструктор от
  `AbstractFile` (`from_file`) и очистка: колонки `case_id path exists date size
  directory permissions permissions_mask owner group symlink`.
- `synced_attributes.tsv` — `SyncedFileAttributes`: 11 сценариев (обновление в
  конструкторе, ленивое обновление по геттеру, `ttl < 0`, пере-включение TTL,
  ручной `updateAttributes`, сеттеры без сброса срока, `updateExpirationDate`,
  все сеттеры): колонки `case_id update_count path exists date size directory
  permissions permissions_mask owner group symlink seen_path ttl has_expired
  expiration_is_max symlink_before_getter`. `seen_path` — значение пути,
  прочитанное внутри `updateAttributes` (в Java — через реентерабельный
  `getPath`, в Rust — из `&mut SimpleFileAttributes`).
  Потребитель: `crates/mc-vfs/tests/file_fixture.rs` (методы/пары/расширения) и
  `crates/mc-vfs/tests/permissions_fixture.rs` (права, паддинг, атрибуты и
  synced-сценарии; строка `from_file` в `attributes.tsv` дополнительно
  сверяется unit-тестом `file.rs` через `MockFile`).

### `factory/`

Снято с `Credentials`, `AuthException`, `ProxyFile`, `CachedFile` и
`FileFactory`/`ProtocolProvider`/`Authenticator` (режим `factory` в
`Fixtures.java`; JVM запускается с `-Duser.home=/home/fixture`):

- `credentials.tsv` — `Credentials`: логин/пароль, `getMaskedPassword`
  (эмодзи, переводы строк `\n`/`\r`/`\u2028`/`\u0085` не заменяются — как
  Java `replaceAll(".", "*")`), `isEmpty`, `hashCode` (точный Java `int`),
  `equals`/`equals(Object, true)` и `toString`: колонки `case_id kind a_login
  a_password b_login b_password masked empty hash_code equals
  equals_password_sensitive hash_equal to_string`.
- `auth_exception.tsv` — `AuthException.getURL()` и `getMessage()` (включая
  `null`, пустое сообщение и пробелы): колонки `case_id location message url
  message_out`.
- `proxy.tsv` — `ProxyFile` над `AbstractFile`-заглушкой: делегирование всех
  геттеров, прав, операций (`supported_ops` в порядке `FileOperation.values()`),
  `toString`/`equals`/`hashCode`, `getAncestor`/`getTopAncestor`/`hasAncestor`
  и типизированные `getAncestor(Class)`/`hasAncestor(Class)` для прямой
  обёртки и цепочки из двух прокси: колонки `case_id url name extension
  base_name absolute_path canonical_path separator hidden can_read is_root
  is_browsable date size parent_url exists owner can_get_owner group
  can_get_group permissions_int permissions_mask permissions_string
  changeable_permissions directory archive symlink system free_space
  total_space root_url volume_url supported_ops to_string equals_probe
  hash_equal has_ancestor ancestor_is_proxied top_is_probe ancestor_of_proxy
  ancestor_of_probe ancestor_of_string`.
- `cached.tsv` — `CachedFile` над считающей заглушкой: для каждого геттера
  значение и число обращений к underlying после первого и второго вызова
  (`getVolume`, `getBaseName`, `getChangeablePermissions` не кэшируются):
  колонки `case_id method value calls_first calls_second`.
- `cached_recursion.tsv` — рекурсивная и нерекурсивная обёртка результатов
  `getParent`/`getRoot`/`getCanonicalFile`/`ls` (`is_cached` = результат
  является `CachedFile`): колонки `scenario method value is_cached calls_first
  calls_second`.
- `file_factory.tsv` — `FileFactory`/`SchemeRegistry`: регистрация/замена/
  удаление провайдера без учёта регистра имени схемы, `protocols()`,
  аутентификация для схем с `AuthenticationRequired`/`AuthenticationOptional`/
  `NoAuthentication`, уже заданные credentials, явный `null`-authenticator,
  `null` по умолчанию, `parent`, пропуск аутентификации для `file` и ошибка
  неизвестного протокола: колонки `case_id key value`.
  Потребитель: `crates/mc-vfs/tests/factory_fixture.rs`.

### `conf/`

- `values.tsv` — разбор и форматирование значений Java-классами
  `Configuration`/`ValueList`: колонки `case_id`, `kind`, `input`, `separator`,
  `result`; `kind` задаёт операцию (`int_parse`, `float_format`, `list_split`,
  `list_join`, …), `err` — ошибка разбора, `<empty>` — пустой список/строка
  (в `input` пустое поле означает пустую строку, `<empty>` — пустой список).
- `operations.tsv` — сценарий операций над `Configuration` с записью событий
  `ConfigurationEvent` через `ConfigurationListener`: колонки `step`, `result`,
  `events`; события через `|`, `-` — событий нет, `<none>` — удаление,
  `<empty>` — пустое значение.
- `xml/basic.xml`, `xml/empty.xml`, `xml/empty_items.xml` — побайтовый вывод
  `XmlConfigurationWriter` (корни `prefs`/`preferences`, вложенные секции,
  экранирование, пустые корень/секция/переменная).
- `xml_reader.tsv` — семантика `XmlConfigurationReader`/`Configuration.read`:
  колонки `case_id`, `input`, `result` (экранирование `\\`, `\t`, `\n`,
  `\r`); `input` — XML, `result` — `<empty>` или отсортированные пары
  `key=value` через `|`, `err` — ошибка разбора. Покрывает корень, секции,
  CDATA, сущности, комментарии, DOCTYPE/PI, самозакрывающиеся элементы,
  обрезку пробелов, CRLF, дубликаты и синтаксические ошибки.
- `properties_reader.tsv` — семантика `java.util.Properties.load(Reader)`:
  те же колонки и формат результата; комментарии, продолжение строк,
  разделители, escape-последовательности, `\uXXXX` (включая суррогатные
  пары), переводы строк, дубликаты и ошибки.
- `properties_writer.tsv` — экранирование `Properties.store(Writer)` без
  комментария с датой: колонки `case_id`, `key`, `value`, `line`; `line` —
  сохранённая строка записи без завершающего `\n`.

Генератор (`Fixtures ... conf`) использует только публичный API
`commons-conf`; сценарий и кейсы заданы в `scripts/gen-fixtures/Fixtures.java`.

### `archives/`

- `spec.tsv` — вход: `path` (каталоги с `/`), `kind`, `mode` (octal), `mtime_ms`,
  `content_hex` (`-` = пусто).
- `sample.zip`, `sample.tar` — архивы, собранные из `spec.tsv` стандартными
  Java-писателями (ZIP — `STORED`, фиксированные даты; TAR — `commons-compress`).
- `zip-extracted.tsv`, `tar-extracted.tsv` — обход через оригинальные
  `ZipArchiveFile`/`TarArchiveFile` (`ls()` рекурсивно, затем
  `getInputStream()`): `path`, `dir`, `size`, `perms`, `perm_int`, `perm_mask`,
  `content_hex` (`-` для каталогов). Порядок строк — по `path`.
  ZIP-записи без POSIX-атрибутов получают дефолтные права `0644`/`0755`,
  TAR сохраняет режимы из `spec.tsv` — расхождение намеренно зафиксировано.
- `formats.tsv` — таблица форматов `Archiver` (`format_id`, `name`, `extension`,
  `supports_many`, `supports_comment`, `supports_password`, вхождение в
  `getFormats(false/true)`).
- `normalize.tsv` — `Archiver.normalizePath` (6 кейсов: `\`, каталог со
  слешем и без, уже нормализованный путь).
- `entries.tsv` — `ArchiveEntry`: 7 записей (обычный файл, каталог, глубокая
  запись с `size = -1`, запись после сеттеров прав/владельца/группы/симлинка/
  ссылки/даты/размера/пути, Unicode, `a//b`, `./a`): путь, тип, дата, размер,
  `exists`, права (octal), владелец/группа, симлинк/цель, имя, глубина,
  равенство с вариантом с `/` и с другим путём.
- `tree_nodes.tsv` — узлы `ArchiveEntryTree` в прямом обходе после добавления
  фиксированного набора записей (автокаталоги, замена каталога, дубликаты
  файлов, `exists` у заменённого узла).
- `tree_find.tsv` — результаты `ArchiveEntryTree.findEntryNode` для 14 проб,
  включая пустой путь, `/`, завершающий `/` и отсутствующие пути.
- `providers.tsv` — расширения встроенных провайдеров форматов
  (`ZipFormatProvider`, `TarFormatProvider`, `Gzip/ Bzip2/ XzFormatProvider`,
  `IsoFormatProvider`, `ArFormatProvider`, `CpioFormatProvider`,
  `RpmFormatProvider`, `LstFormatProvider`, `SevenZipFormatProvider`,
  `RarFormatProvider`): `provider`, `format_name`, `extensions` (через
  запятую). Для `iso` зафиксировано расхождение
  (бэклог #67): Java-провайдер объявляет `.iso,.nrg`, в порте NRG не
  портирован и остаётся `.iso`.
- `single_names.tsv` — имя/дата единственной записи однозаписных сжатых
  архивов (`gzip`/`bzip2`/`xz`): отбрасывание расширения и подстановка `.tar`
  для `.tgz`/`.tbz2`/`.txz`/`.tar.*`; `entry_size = -1`, `entry_date` — дата
  файла архива.
- `iso-cases/*.iso` — 4 детерминированных ISO-образа, собранных `Fixtures.java`
  (`buildIsoImage`): `plain.iso` (ISO 9660: вложенный каталог, пустой файл,
  файл на 3000 байт, разные длины имён), `joliet.iso` (PVD + boot record в
  секторе 17 + Joliet SVD в секторе 18, level 2, UTF-16BE-имена с кириллицей и
  длинным именем), `raw2352.iso` и `raw2336.iso` (то же дерево в «сырых»
  секторах 2352/2336 байт с пропусками заголовка и ECC). Образы дополнены
  нулевыми секторами до 33: Java-парсер ищет Joliet SVD в секторах 17–32 и
  падает на EOF.
- `iso_entries.tsv` — обход `IsoArchiveFile` (`getEntryIterator` +
  `getEntryInputStream`): `case_id`, `path`, `dir`, `date_seconds`, `size`,
  `content_hex` (`-` для каталогов). Порядок строк — порядок обхода Java (BFS:
  записи каталога, затем подкаталоги); дата в секундах, потому что
  `Calendar.getInstance()` в оригинале оставляет миллисекунды момента разбора.
  Rock Ridge и multi-extent в Java не поддерживаются — они покрыты Rust-тестами
  на синтетических образах (`crates/mc-archive/src/iso.rs`).
- `ar-cases/*.ar` и `ar_entries.tsv` — 3 детерминированных ar-архива
  (`plain.ar` — короткие имена, нечётный размер и пустой файл; `bsd_names.ar` —
  BSD-имя `#1/26` с NUL-дополнением; `gnu_names.ar` — таблица `//`, ссылки
  `/0`/`/offset` и запись `/` таблицы символов до `//`), снятые `ArArchiveFile`:
  `case_id`, `path`, `dir`, `date_ms`, `size`, `content_hex`.
- `cpio-cases/basic.cpio` и `cpio_entries.tsv` — детерминированный `newc`-архив
  (файлы, каталог `./dir/`, пустой файл, symlink-запись как обычный файл) с
  inode, проходящими сигнатуру Java `070701000`, снятый `CpioFormatProvider`.
  Форматы `crc`/`odc`/binary покрыты Rust-тестами на синтетических архивах
  (Java-провайдер их не открывает из-за жёсткой проверки сигнатуры).
- `rpm-cases/*.rpm` и `rpm_entries.tsv` — 2 детерминированных RPM-пакета:
  `basic.rpm` с тегами `NAME`/`VERSION`/`RELEASE`/`ARCH`/`PAYLOADFORMAT`/
  `PAYLOADCOMPRESSOR` и payload из cpio-байтов (как их отдаёт 7-Zip без
  распаковки), `fallback.rpm` без имени/архитектуры в заголовке (fallback на
  lead и `arm`/`xz`). Снято `RpmFormatProvider`: единственная запись payload,
  `date_ms = -1`.
- `lst-cases/basic.lst` и `lst_entries.tsv` — LST-список с файлом в корне,
  каталогом `dir\`, вложенными файлами и лояльной датой `1:2.3`. Генератор
  подставляет вместо `<BASE>` временный каталог с файлами (`hello.txt`,
  `dir/nested.txt`, `dir/long-name.txt` на 3000 байт); `lst_entries.tsv` не
  содержит абсолютных путей. Снято `LstArchiveFile`.
- `sevenz-cases/*` и `sevenz_entries.tsv` — 7 детерминированных архивов,
  собранных `7zz` 26.02 из файлов с mtime `2023-11-14 22:13:20 MSK`
  (`@1699989200`, в golden `date_ms = 1699989200000`): `plain.7z` (LZMA2,
  солидный: каталоги `dir/`, `папка/`, пустой `empty.txt`,
  `dir/nested.txt` = `nested\n`, `hello.txt` = `hello 7z\n`,
  `папка/файл.txt` = `привет\n`), `bzip2.7z` (`BZip2`, только
  `dir/nested.txt` и `hello.txt`), `ppmd.7z` (`PPMd`), `copy.7z` (`Copy`,
  несолидный), `data_encrypted.7z` (LZMA2 + 7zAES, пароль `secret`,
  заголовки открыты), `headers_encrypted.7z` (`-mhe=on`, пароль
  `secret`), `split.7z.001`/`.002` (тот же `plain.7z`, разрезанный
  `-v145b` на 145 + 112 байт; склеенные тома побайтово равны `plain.7z`).
  Команды сборки:

  ```bash
  # входные файлы: dir/nested.txt, hello.txt, папка/файл.txt, empty.txt с mtime @1699989200
  7zz a -bd -y plain.7z dir папка empty.txt dir/nested.txt hello.txt папка/файл.txt
  7zz a -bd -y -m0=BZip2 bzip2.7z dir/nested.txt hello.txt
  7zz a -bd -y -m0=PPMd ppmd.7z dir/nested.txt hello.txt
  7zz a -bd -y -m0=Copy copy.7z dir/nested.txt hello.txt
  7zz a -bd -y -psecret data_encrypted.7z dir/nested.txt hello.txt
  7zz a -bd -y -psecret -mhe=on headers_encrypted.7z dir/nested.txt hello.txt
  7zz a -bd -y -v145b split.7z dir папка empty.txt dir/nested.txt hello.txt папка/файл.txt
  ```

  `plain`/`bzip2`/`ppmd`/`copy`/`split` воспроизводятся побайтово (SHA-256
  совпадает); у зашифрованных 7z свежие соль/IV меняют байты при каждой
  сборке, поэтому golden снят с закоммиченных файлов. `sevenz_entries.tsv`
  снят `SevenZipFormatProvider` (7-Zip binding), 23 строки, колонки
  `case_id`, `path`, `dir`, `date_ms`, `size`, `content_hex` (`-` для
  каталогов); `data_encrypted`/`headers_encrypted` читаются с паролем
  `secret`.
- `rar-cases/*` и `rar_entries.tsv` — 8 файлов (7 архивов): `rar4_store.rar`,
  `rar5_store.rar`, `rar5_multipart.part1.rar`/`.part2.rar` собираются
  `Fixtures.java` (`buildRar4Archive`/`buildRar5Archive`, дата
  `2023-11-14 22:13:20 UTC`); `crypted.rar` (пароль `unrar`), `solid.rar`,
  `comment-hpw-password.rar` (пароль `password`, заголовки зашифрованы) и
  `unicode-entry.rar` скопированы без изменений из тестового набора
  крейта `unrar` 0.5.8 (`data/*.rar`, SHA-256 совпадает). `rar_entries.tsv`
  снят `RarFormatProvider` (junrar для RAR4, 7-Zip binding для RAR5),
  15 строк тех же колонок. RAR4 хранит DOS-дату без зоны: golden снят JVM
  с `-Duser.timezone=UTC`, а `unrar-rs` в порте трактует её в локальной
  зоне хоста — `rar_entries_fixture` сверяет дату RAR4 с допуском ±14 ч
  (бэклог #69), RAR5-даты совпадают точно.

- `zip_names.tsv` и `zip-cases/*.zip` — 12 детерминированных `STORED`-архивов
  (1980-01-01 UTC) с именами/флагами/атрибутами: UTF-8 с флагом и без,
  CP437, CP866, Unicode Path extra `0x7075`, BOM, битый UTF-8 с флагом,
  Unix-режим файла и `0`, режим у DOS-платформы, симлинк. Колонки:
  `case_id`, `flags`, `platform`, `unix_mode`, `java_path`, `java_name`,
  `java_perm_int`, `java_perm_mask`, `java_symlink`, `java_link_target`,
  `content_hex`.
  Расхождения с Java документированы в тесте (бэклог #66): для `cp437`
  Rust декодирует `café.txt` (Java через ICU — `caf‚.txt`, windows-1252),
  для `cp866` — `папка/файл.txt` (Java — мусор как UTF-16LE), для
  `unicode_extra` — `новое.txt` (Java игнорирует `0x7075` и видит
  `oldname.txt`); DOS-время трактуется как UTC (`1980-01-01 = 315 532 800 000`
  мс), а в Java — в локальной зоне.

Потребитель фикстур `mc-archive` —
`crates/mc-archive/src/fixture_tests.rs` (17 тестов; этап 5.1 — 5, этап 5.2 —
сверка `sample.zip`/`sample.tar`, `providers.tsv`, `single_names.tsv`,
`zip_names.tsv`, этап 5.3 — `iso_entries.tsv`, этап 5.4 — `ar_entries.tsv`,
`cpio_entries.tsv`, `rpm_entries.tsv`, `lst_entries.tsv`, этап 5.5 —
`sevenz_entries.tsv`, `rar_entries.tsv`); генератор —
`Fixtures ... archive`.

Даты записей архивов в `zip-extracted.tsv`/`tar-extracted.tsv` не входят:
`java.util.zip` хранит DOS-время с округлением и локальной зоной, а для
распаковки важнее метаданные и содержимое. В `zip_names.tsv` дата проверяется
как UTC-значение 1980-01-01.

### `prefs/`

Снято с `mucommander-preferences` (`MuPreferences`, `MuPreference`,
`AppearanceMode`, `SystemIconsPolicy`, `PlatformManager`/`UserPreferencesDir`,
`com.mucommander.io.backup.*`):

- `preferences.tsv` — метки `MuPreference.values()` в порядке объявления Java
  (58 строк, `index`, `label`). Потребитель:
  `crates/mc-prefs/tests/prefs_fixture.rs`.
- `enums.tsv` — `AppearanceMode.fromString` (включая `null` → `light`, NBSP,
  регистр/пробелы), метки `SystemIconsPolicy` и `MuPreference.getByLabel`
  (`<none>` для неизвестных/`null`): колонки `case_id`, `kind`, `input`, `result`.
- `defaults.tsv` — публичные `static final` константы `MuPreferences` (умолчания,
  `CUSTOM_LOOK_AND_FEELS_SEPARATOR`, значения тем/стартовых папок); константа
  `DEFAULT_ENABLE_SYSTEM_NOTIFICATIONS` намеренно исключена — она зависит от ОС и
  проверяется Rust unit-тестами.
- `backup.tsv` — сценарии `BackupOutputStream.close(boolean)` и
  `BackupInputStream`: колонки `case_id`, `op`, `initial_target`, `initial_backup`,
  `content`, `backup_on_close`, `read`, `target`, `backup` (`<missing>`/`<error>`,
  строки экранированы). Покрывает запись новой/существующей цели,
  `close(false)`, выбор более крупной резервной копии, равные размеры,
  отсутствующую цель и отсутствие обоих файлов.
- `legacy_preferences.xml` — вход: старые плоские ключи (`show_hidden_files` и др.),
  конфликт старого и нового ключа, `macosx.screen_menu_bar`, неизвестные/устаревшие
  переменные, значения разных типов.
- `migration_read.tsv` — состояние `MuPreferences` после `read()` (колонки `key`,
  `value`, `<none>`): проверяет переименование пяти старых ключей и сохранение
  неизвестных до записи.
- `write_mac.tsv`, `write_mac.xml`, `write_nonmac.tsv`, `write_nonmac.xml` —
  результат `MuPreferences.write()`: остаются только известные настройки,
  `macosx.screen_menu_bar` сохраняется на macOS и удаляется на остальных ОС.
  `*.tsv` — отсортированный дамп дерева, `*.xml` — детерминированный побайтовый
  вывод `XmlConfigurationWriter` (в порядке `TreeMap`, потому что Java
  `Configuration` обходит `HashMap` недетерминированно).
- `folders.tsv` — пути каталога настроек и миграция `~/.mucommander` в XDG
  (`UserPreferencesDir`, macOS и Unix): колонки `case_id`, `os_name`,
  `xdg_config_home`, `appdata`, `result`, `migrated`; `<HOME>`/`<XDG>` заменяют
  временные каталоги. Windows-ветка `PlatformManager` golden не имеет (на Unix-JVM
  с `-Dos.name=Windows` `FileFactory` отвергает Unix-пути) — покрыта Rust
  unit-тестами.

Генератор `Fixtures ... prefs` запускается дважды с `-Dos.name=Linux` и
`-Dos.name="Mac OS X"` (чтобы получить оба варианта `write_*.xml`), а
`prefs-folder` — отдельным JVM на каждый случай с подставленными `-Duser.home`,
`XDG_CONFIG_HOME`/`APPDATA` (см. `scripts/gen-fixtures.sh`). Для доступа к
package-private `MuPreferences.read/write` используется
`scripts/gen-fixtures/PrefsProbe.java`.

### `io/`

Снято с `mucommander-commons-io` (этап 3.1 — потоки и контрольные суммы;
этап 3.2 — кодировки и утилиты; этап 3.3 — ограничение пропускной способности):

- `checksums.tsv` — контрольные суммы `ChecksumInputStream` с
  `CRC32MessageDigest`/`Adler32MessageDigest` и `ByteUtils.toHexString`:
  колонки `case_id`, `input_hex`, `crc32_value`, `crc32_digest_hex`,
  `crc32_string`, `adler32_value`, `adler32_digest_hex`, `adler32_string`.
  Строки: пустой ввод, `abc`, `123456789`, байты `00..ff`. Потребитель:
  `crates/mc-io/tests/io_fixture.rs` (проверяет `Crc32`/`Adler32`, потоки
  чтения и записи; строка дайджеста — в нижнем регистре).
- `streams.tsv` — поведение `StreamUtils`, `BoundedInputStream`/
  `BoundedOutputStream`, `CounterInputStream`/`CounterOutputStream`,
  `MultiOutputStream` и `ByteCounter`: колонки `case_id`, `operation`,
  `input_hex`, `result_hex`, `value`. `-` в `input_hex`/`result_hex` означает
  отсутствие данных (счётчик), `result_hex` у `multi_output` — два потока
  через `:`. Покрывает лимиты, `skip`, счётчики, `copyChunk` и `readUpTo`.
- `throughput.tsv` — `ThroughputLimitInputStream`: колонки `case_id`,
  `operation`, `input_hex`, `result_hex`, `value`. Семь кейсов в пределах одной
  секунды (без ожиданий): копирование без лимита и с лимитом 1000, `read`/`skip`
  с учётом квоты, обрезка одного `read` до квоты, смена лимита после чтения,
  подмена потока с сохранением счётчика, обрезка `skip` до квоты. Сброс квоты
  по секунде и блокировка `Some(0)` проверяются Rust unit- и интеграционными
  тестами.
- `base64.tsv` — `Base64Table` (все четыре таблицы), `Base64Encoder`/
  `Base64Decoder`, `Base64InputStream`/`Base64OutputStream`: колонки
  `case_id`, `operation`, `table`, `input_hex`, `result_hex`, `status`
  (`ok`/`err`). Покрывает кодирование/декодирование всех таблиц, пустой ввод,
  все байты `00..ff`, пробелы/мусор и обрезанную группу в потоке, ошибки
  длины/символов и переносы `\r\n` (границы 56/57/58/152 байт). Столбец
  `table` — `standard`, `url_safe`, `filename_safe`, `regexp_safe`.
- `bom_stream.tsv` — `BOMInputStream`: колонки `case_id`, `input_hex`,
  `bom_encoding` (`-` без BOM), `remaining_hex`. Проверяет все пять сигнатур,
  поглощение BOM, возврат ведущих байт и выбор самого длинного BOM
  (UTF-32LE против UTF-16LE).
- `bom_writer.tsv` — побайтовый вывод `BOMWriter` для пяти кодировок на
  ASCII- и Unicode-тексте: колонки `case_id`, `encoding`, `input_utf8_hex`,
  `output_hex`.
- `bom_instance.tsv` — `BOM.getInstance`: колонки `case_id`, `input`, `result`
  (`-` = null): канонические имена, регистр, алиасы и не-Unicode кодировки.
- `bom_reader.tsv` — `BOMReader`: колонки `case_id`, `input_hex`,
  `default_encoding`, `bom_encoding`, `output_utf8_hex`; BOM всех пяти
  кодировок, кодировка по умолчанию без BOM и алиас `UnicodeLittle`.
- `binary.tsv` — `BinaryDetector.guessBinary` для среза и потока
  (`operation` = `bytes`/`stream`): колонки `case_id`, `operation`,
  `input_hex`, `binary` (`1`/`0`); NUL, BOM UTF-8/16/32, невалидный UTF-8 и
  лимит 1024 байта потока.
- `byte_utils.tsv` — `ByteUtils.setBit` и `toHexString`: колонки `case_id`,
  `operation`, `input`, `result`; для `set_bit` вход `value:bit:enabled`.
- `encoding.tsv` — `EncodingDetector.detectEncoding` для случаев, где ICU и
  минимальный детектор порта совпадают (BOM, UTF-8, UTF-16 без BOM, короткий
  ввод): колонки `case_id`, `input_hex`, `encoding` (`-` = null). Намеренные
  расхождения (ASCII → `UTF-8` вместо ICU `ISO-8859-1`, отсутствие legacy
  кодировок) покрыты Rust unit-тестами и описаны в журнале этапа 3.2.

Генератор `Fixtures ... io` (см. `scripts/gen-fixtures.sh`).

### `command/`

Снято с `com.mucommander.command.*` (`Fixtures ... command`, JVM запускается с
`-Duser.dir=/fixture/cwd`; входы — `associations.xml`, `commands.yaml`,
`commands-legacy.xml`):

- `tokens.tsv` — `Command.getTokens(String, AbstractFile[])` и
  `hasSelectedFileKeyword` для 43 случаев (без подстановки, один файл из
  фиксированного набора `DummyFile`, все файлы, кавычки/экранирование,
  `$f`/`$n`/`$e`/`$b`/`$p`/`$j`, нелегальные ключевые слова). Колонки:
  `case_id`, `command`, `files` (`-`/индекс/`all`), `cwd` (`/fixture/cwd`),
  `tokens` (токены через `|`, пустой — `<empty>`), `has_selected_keyword`.
- `commands_xml.tsv` — события `CommandReader.read` для устаревшего
  `commands-legacy.xml`: `alias`, `display`, `command`, `type`
  (`normal`/`system`/`invisible`; пропуск `open -a Finder $f` и неполных
  записей). Потребитель — `crates/mc-command/src/fixture_tests.rs`.
- `commands_empty.yaml` — вывод `CommandManager.writeCommands()` для пустого
  реестра (`commands: [\n  ]`).
- `commands_loaded.tsv` — `CommandManager.loadCommands()` для `commands.yaml`
  (включая тег `WindowsCmdCommand`, блочные/кавычковые/переносимые длинные
  значения, `null`-поля): `alias`, `display`, `command`, `type`.
- `commands_written.yaml` — вывод `CommandManager.writeCommands()` для набора
  команд (сортировка Java `compareTo`, кавычки/блоки, пустая команда).
- `associations_events.tsv` — события `AssociationReader.read` на
  `associations.xml`: `seq`, `event`, `value1`, `value2` (неизвестные элементы
  и атрибуты игнорируются, association без `command` пропускается).
- `associations_written.xml` — `CommandManager.buildAssociations(new
  AssociationWriter(...))` после загрузки `associations.xml`: сохранён квирк
  Java с инверсией `hidden`/`symlink` и пропуск пустых фильтров.

Потребитель: `crates/mc-command/src/fixture_tests.rs`.

### `process/`

Снято с `com.mucommander.process.*` (`Fixtures ... process`; входные случаи заданы
в генераторе, файлов-входов нет):

- `tokens.tsv` — разбор строки команды `new java.util.StringTokenizer(command)`
  (вариант `ProcessRunner.execute(String, ...)`): 11 случаев (пустая строка,
  только разделители, `\t`/`\n`/`\r`/`\f`, кавычки и `\\` остаются в
  токенах, NBSP не разделитель, кириллица). Колонки: `case_id`, `command`,
  `tokens` (токены через `|`, пустой — `<empty>`).
- `async_listener.tsv` — `AsyncProcessListener.processOutput`/`processDied`/
  `toCompletionStage` (через рефлексию, класс package-private): 8 случаев
  (`Optional.empty()` при коде 0, `String.trim()` Java режет только символы
  `<= U+0020` — NBSP сохраняется, управляющие символы обрезаются, пустой вывод
  при ненулевом коде — `Some("")`). Колонки: `case_id`, `return_value`,
  `output`, `result` (`<none>` = `Optional.empty()`).

Потребитель: `crates/mc-process/src/fixture_tests.rs`.

### `localization/`

- `available_languages.tsv` — теги из `TranslationServiceProvider.getAvailableLanguages()`.
- `language_names.tsv` — отображаемые имена из `languages.properties` (`key`, `name`).
- `strings_{en,ru,de}.tsv` — все ключи словаря для локали, отрендеренные через
  `Translator.get(key)`: раскрыты переменные `$[...]` и `MessageFormat`
  (например `Don''t` → `Don't`). Колонки `key`, `value`.
- `format_{en,ru,de}.tsv` — выбранные ключи с параметрами `Translator.get(key, ...)`:
  `case_id`, `key`, `params` (`|` между параметрами, `-` = нет), `output`.
  Покрывает MessageFormat-параметры, переменные, ключ-заглушку при отсутствии
  значения.

В `strings_*` и `format_*` значения экранированы: `\\`, `\t`, `\n`, `\r`
(при чтении нужно снять экранирование). Локаль задаётся JVM-свойствами
`-Duser.language`/`-Duser.country`, поэтому генератор запускает отдельный JVM на
каждую локаль. Потребитель: `crates/mc-translator/src/fixture_tests.rs`.

### `encoding/`

Снято с `com.mucommander.ui.encoding.EncodingPreferences` и `java.nio.charset.Charset`
(режим `encoding` в `Fixtures.java`, `Fixtures ... encoding`):

- `defaults.tsv` — 11 кодировок `EncodingPreferences.DEFAULT_PREFERRED_ENCODINGS`
  плюс extra-имена (`UTF-16LE`, `UTF-16BE`, `latin1`, `utf8`, `KOI8-U`,
  `windows-1251`, `NO-SUCH`): колонки `case_id`, `name`, `supported`,
  `canonical`, `default`. Проверяет `Charset.isSupported`/`Charset.forName().name()`
  и постоянный список умолчаний.
- `charsets.tsv` — `String.getBytes(Charset)` / `new String(bytes, Charset)` для
  11 кодировок по умолчанию на образцах `hello`, `café`, `Привет`, `€`,
  `日本語`, `😀`, а также декодирование битых последовательностей (`UTF-8`,
  `ISO-8859-1`, `windows-1252`, `UTF-16*`, `Shift_JIS`): колонки `case_id`,
  `encoding`, `operation` (`encode`/`decode`), `input_hex`, `result_hex`,
  `status` (`ok`). Для `encode` вход — UTF-8-байты текста, результат — байты
  кодировки; для `decode` наоборот. Случаи, где JDK расходится с WHATWG
  `encoding_rs` (Big5 кириллица/€, ISO-2022-JP `café`/€/😀, EUC-JP `café`),
  из фикстуры исключены и описаны в `docs/BACKLOG.md` #74.

Потребитель: `crates/mc-encoding/src/fixture_tests.rs`.

### `job/`

Снято с `com.mucommander.job.*`, `FileCollisionChecker` и `JobProgress` (режим
`job` в `Fixtures.java`, `Fixtures ... job`; JVM запускается с
`-Duser.language=en`; входных файлов нет, случаи заданы в генераторе):

- `actions.tsv` — `FileJobAction`: `enum_name`, `action_key`, локализованное
  `action_name` (`SKIP`/`skip`/`Skip`, `APPEND`/`resume`/`Resume`, …).
- `collisions.tsv` — `FileCollisionChecker.checkForCollision` на временном
  дереве `LocalFile` (12 случаев: нет коллизии, существующий файл/каталог,
  тот же файл/каталог, источник-предок ребёнка/вложенного файла, отсутствующий
  ребёнок): `case_id`, `source`, `dest`, `code`, `name`.
- `progress.tsv` — `JobProgress.calcJobProgress` для `FileJob` и
  `TransferFileJob`-проб (14 сценариев: label-only/full, пауза, 0 %, `FINISHED`/
  `INTERRUPTED`, скорости и ETA, неизвестный размер, `totalBps == 0` → `∞`,
  нулевое эффективное время, пустой transfer label). Колонки входа:
  `case_id`, `transfer`, `full_update`, `state`, `status`, `end_date`,
  `effective_time`, `pause_start`, `total_percent`, `total_bytes`,
  `skipped_bytes`, `file_percent`, `file_size`, `file_bytes`, `last_time`;
  выхода: `ret`, `job_status`, `file_pct_int`, `file_text`, `bytes_total`,
  `total_bps`, `last_time_out`, `current_bps`, `total_pct_int`, `total_text`,
  `effective_out`, `pause_start_out` (`-` = null, `<empty>` = пустая строка,
  экранирование `\\`, `\t`, `\n`, `\r`).
- `status.tsv` — строка статуса по умолчанию `FileJob.getStatusString` до и
  после `nextFile` (`Processing ` / `Processing 'file.txt'`).
- `collision_actions.tsv` — `FileCollisionDialog.FileCollisionAction`:
  `enum_name`, `action_key`, локализованное `action_name` (8 действий,
  `ASK`/`ask`/`Ask`, `OVERWRITE_IF_SIZE_DIFFERS`/…, `RESUME`/`resume`/`Resume`).
- `impl_status.tsv` — строки статуса реализаций `CopyJob` (Copy/Download),
  `MoveJob`, `DeleteJob`, `MkdirJob` до/после `nextFile` и статус
  `Verifying 'file.txt'` при проверке целостности: `case_id`, `status`,
  `current_filename` (`<empty>` для пустого имени).

Потребитель: `crates/mc-job/src/fixture_tests.rs` (6 golden-тестов + проверка
URL-хендлов для proptest).

### `text/`

Снято с `com.mucommander.text.CustomDateFormat`, `DurationFormat` и `SizeFormat`
(режим `text` в `Fixtures.java`, `Fixtures ... text`; JVM запускается с
`-Duser.language=en -Duser.country=US -Duser.timezone=UTC`; входных файлов нет):

- `duration.tsv` — `DurationFormat.format` (перенесён из `job/` в 8.9): 14
  случаев (0/499/500 мс, секунды/минуты/часы/сутки/месяцы/годы, округление
  `Math.round(float)`, переполнение → `∞`, отрицательные значения): `case_id`,
  `duration_ms`, `output`.
- `size_format.tsv` — `SizeFormat.format` (39 случаев: отрицательный размер,
  байты с длинной/короткой/без единицы и пробелом, `ROUND_TO_KB`, границы 1–10
  КБ/МБ/ГБ/ТБ, дроби `float`/`double`, `DIGITS_SHORT/MEDIUM/FULL`,
  группировка разрядов, `/s` и пробел): `case_id`, `size`, `format` (маска),
  `output`.
- `size_units.tsv` — `SizeFormat.getUnitString` и `getUnitBytes` для единиц
  0–5 (включая неизвестную) и скоростного суффикса: `case_id`, `operation`
  (`unit_string`/`unit_bytes`), `unit`, `speed` (`0`/`1`/`-`), `output`.
- `date_format.tsv` — `CustomDateFormat.getDateFormatString` + `format` для 6
  конфигураций `date_format`/`date_separator`/`time_format` (включая кавычки
  `'Date:'`/`'at'`) × 5 моментов (эпоха, високосные 2000/2024, отрицательный
  `-1`): `case_id`, `date_format`, `date_separator`, `time_format`, `date_ms`,
  `output`.
- `date_separator.tsv` — `CustomDateFormat.replaceDateSeparator`: 7 случаев
  (`/` без изменений, `.`/`-`/`:`, пустой и `null` разделитель): `case_id`,
  `pattern`, `separator` (`<null>`/`<empty>`), `output`.

Потребители: `crates/mc-text/src/fixture_tests.rs` (5 golden-тестов) и приёмка
CLI `crates/mc-cli/tests/cli.rs` (`mc format`).

### `os-linux/`

Снято с `mucommander-os-linux` (этап 10.1, `Fixtures ... oslinux`):

- `cases.tsv` — вход: `case_id`, `env` (`KEY=VALUE` через `;`, `-` — пусто),
  `scripts` (`name` — заглушка без вывода, `name=output` — печатает `output`).
- `detection.tsv` — доступность всех 10 адаптеров
  (`LinuxOperatingSystemServiceProvider.getDesktopAdapters`: GNOME/KDE3/4/5/Xfce
  configured и guessed): `case_id`, `adapter` (`toString`), `available` (`0`/`1`).
- `commands.tsv` — команды, зарегистрированные `init` победившего адаптера:
  `case_id`, `alias`, `command`, `display`, `type` (`SYSTEM_COMMAND`).
- `summary.tsv` — победитель `DesktopManager`-приоритета, интервал
  `getMultiClickInterval`, результат `CommandManager.getCommandForFile` для
  имён `script` (без расширения) и `doc.txt`: `case_id`, `winner`,
  `multiclick`, `file_script`, `file_doc`.
- `trash.tsv` — `GnomeTrash` при `-Duser.home=<HOME>`: перемещение
  `report.txt` (коллизия → `report_1.txt`), `README`, каталога `folder`,
  содержимое `.trashinfo` (пути `<WORK>`, дата `<DATE>`), `item_count`,
  `isTrashFile` для исходного/перемещённого пути и корня корзины:
  `key`, `name`, `value`.

Потребитель: `crates/mc-os-linux/src/fixture_tests.rs` (2 golden-теста).

### `os-macos/`

Снято с `mucommander-os-macos` (этап 10.2, `Fixtures ... osmacos`; нужен
macOS-хост — Java-оригинал проверяет `OsFamily.MAC_OS` и использует
`osascript`/`xattr`):

- `cases.tsv` — вход: `case_id`, `dscl_output` (строки вывода с `\n`,
  `-` — команды нет), `dscl_exit`.
- `adapter.tsv` — `OSXDesktopAdapter`: `case_id`, `key`
  (`name`/`available`/`shell`/`multiclick`), `name` (`-`), `value`.
- `commands.tsv` — команды, зарегистрированные `init`: `case_id`, `alias`,
  `command`, `display`, `type` (`SYSTEM_COMMAND`).
- `open_with.tsv` — сценарии `duti_missing`/`duti_bad_help`/`duti_normal`
  (фейковые `dscl`/`user-shell`/`duti`/`mdfind`): `case_id`, `key`
  (`can_enable`/`available`/`uti`/`apps_count`/`app`), `name` (расширение,
  индекс или `-`), `value` (для `app` — `display|alias|command|type`).
- `trash.tsv` — `OSXTrash` через фейковый `osascript`: `can_move`,
  `is_trash`, `can_empty`/`can_open`, `count`, `empty`, `move`, точные
  AppleScript-скрипты и аргументы `-s o` (`script`/`args`), ошибки
  (`trash_count_nan`, `trash_count_fail`, `trash_actions_fail`); `case_id`,
  `key`, `name`, `value`.
- `applescript.tsv` — `AppleScript.execute`: `case_id`, `script`, `success`,
  `output` (успешный вывод `2` и текст ошибки).
- `comments.tsv` — `OSXFileUtils.getSpotlightComment` (бинарный plist от
  dd-plist через `XAttrUtils`, временные файлы): `case_id`, `hex`, `comment`
  (`-` — `null`: нет xattr или невалидный plist; в Java последний даёт
  неперехваченный `IllegalArgumentException` от dd-plist, порт возвращает
  `None`; пустая строка — пустой комментарий).

Потребитель: `crates/mc-os-macos/src/fixture_tests.rs` (4 golden-теста).

### `core/`

Golden-фикстуры ядра смены каталога (этап 8.6, `Fixtures ... location`;
Swing-панели в генераторе не создаются, `FolderPanel` передаётся `null`):

- `nullable_file.tsv` — поведение `com.mucommander.core.NullableFile`
  (`file:///nonexistent/path/missing.txt`, конструктор и класс пакетно-приватные,
  вызываются рефлексией): `probe`, `value`; значения — числа, `-` (null),
  `ok`, `unsupported:<FileOperation>`, `error:<Exception>`. Зафиксированы квирки
  оригинала: `isFileOperationSupported` возвращает `true` для всех 14 операций
  (методы не помечены аннотацией `@UnsupportedFileOperation`), а
  `getInputStream`/`getOutputStream`/`getRandomAccessInputStream`/
  `getRandomAccessOutputStream` бросают `UnsupportedFileOperationException` с
  перепутанными операциями (`WRITE_FILE`/`READ_FILE`/`RANDOM_WRITE_FILE`/
  `RANDOM_READ_FILE`), `mkdir` — no-op, `getPermissions`/`getChangeablePermissions`
  — `null`.
- `workable_folder.tsv` — `LocationChanger.getWorkableFolder` (пакетно-приватный
  метод, вызывается рефлексией на `new LocationChanger(null, null, null)`) для
  несуществующих локальных путей под `<TMP>/existing/` и `<TMP>/existing/sub/`:
  `case_id`, `input`, `result` (первый существующий родитель с завершающим `/`),
  `exists`, `is_directory`.
- `global_history.tsv` — `GlobalLocationHistory.locationChanged` (через
  `LocationEvent`): порядок вставки (`LinkedHashSet`), перенос повторно
  посещённой локации в конец, лимит 100 (вытеснение первой), `contains`,
  копия из `getHistory()`; `step`, `action`, `input`, `history` (`;`-список),
  `contains`, `contains_url`. Одноэлементный singleton сбрасывается рефлексией
  перед сценарием и в конце.
- `local_history.tsv` — `LocalLocationHistory` (конструктор с `null` вместо
  `FolderPanel`, поэтому `goBack`/`goForward` не снимаются):
  `tryToAddToHistory` (дубликат текущей локации не добавляется, сравнение без
  credentials/properties и завершающего `/`), `hasBackFolder`/`hasForwardFolder`,
  `getBackFolders`/`getForwardFolders` (недавние первыми), `historyContains`,
  `getLastRecallableFolder` (только существующий локальный каталог, не
  съёмный диск; `<TMP>` — временный каталог).
- `browse_actions.tsv` — `BrowseLocationThreadAction`: `enum_name`, `action_key`,
  локализованное `action_name` (`CANCEL`/`cancel`/`Cancel`, …).

Потребитель: `crates/mc-core/src/fixture_tests.rs` (5 golden-тестов). У
`BrowseLocationThread`, `LocationChanger`, `ChangeFolderThread` и
`FolderChangeMonitor` golden-фикстур нет: их поведение завязано на Swing
`FolderPanel`/`MainFrame`/`FileTable` и проверяется unit-тестами порта (см.
`docs/BACKLOG.md` #77).

### `ops/`

- `operations.tsv` — `AbstractFile.copyTo`/`moveTo`/`deleteRecursively` на
  дереве, которое строит генератор (каталог, файлы, симлинки): `case_id`, `op`,
  `source`, `dest`, `status` (`ok`, имя `FileTransferError` или `err`) и `tree` —
  снимок дерева после операции (`rel=содержимое`, `rel/`, `rel@цель`).
- `canonical_missing.tsv` — `getCanonicalPath` несуществующих путей: симлинки в
  существующем префиксе разыменовываются.

Потребитель: `crates/mc-vfs-local/tests/ops_fixture.rs`. Генератор
`Fixtures ... ops`.

## Чтение из тестов

`mc-testkit` даёт `fixtures_dir()` и `fixture_path(relative)` — путь к этому
каталогу относительно корня workspace; внешних зависимостей у крейта нет.
