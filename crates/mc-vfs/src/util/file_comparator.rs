//! Сортировка файлов (`FileComparator` Java-оригинала).
//!
//! Критерии совпадают с Java-оригиналом: имя, размер, дата, расширение,
//! права, владелец и группа; поддерживаются порядок по возрастанию/убыванию,
//! размещение каталогов первыми, естественная сортировка номеров в именах
//! (`Mode::Natural`, как в Finder/Explorer) и пользовательская функция имени.
//!
//! Отличия от Java-оригинала:
//!
//! - локаль и ICU `Collator` не используются: имена сравниваются в порядке
//!   Java `String.compareTo` (UTF-16 code units, [`java_string_compare`]),
//!   а `StringUtils.compareIgnoreCase` — посимвольным Unicode-свёртыванием
//!   регистра. Локально-зависимая сортировка отложена (выбор
//!   Unicode-collation — `docs/BACKLOG.md`);
//! - `equals(Object)` не портирован (`FileComparator` сравнивается по
//!   значению только там, где это нужно потребителю);
//! - `getCharacterValue` в Java-оригинале объявлен, но нигде не вызывается —
//!   не портирован.

use std::borrow::Cow;
use std::cmp::Ordering;

use crate::file::{FileHandle, java_string_compare};

/// Критерий сравнения файлов (`FileComparator.CRITERION`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Criterion {
    /// Имя файла (`NAME`).
    Name,
    /// Размер файла; каталоги считаются размером 0 (`SIZE`).
    Size,
    /// Дата модификации (`DATE`).
    Date,
    /// Расширение (`EXTENSION`).
    Extension,
    /// Права (`PERMISSIONS`).
    Permissions,
    /// Владелец (`OWNER`).
    Owner,
    /// Группа (`GROUP`).
    Group,
}

/// Режим сравнения имён (`FileComparator.Mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Лексикографическое сравнение (`LEXICOGRAPHIC`).
    Lexicographic,
    /// Естественное сравнение номеров (`NATURAL`).
    Natural,
}

impl Mode {
    /// Выбирает режим по флагу `useLexicographicSort` (`Mode.getMode`).
    #[must_use]
    pub const fn from_lexicographic(use_lexicographic_sort: bool) -> Self {
        if use_lexicographic_sort { Self::Lexicographic } else { Self::Natural }
    }
}

enum NameSource {
    FileName,
    Custom(Box<dyn Fn(&FileHandle) -> String + Send + Sync>),
}

impl NameSource {
    fn name<'a>(&'a self, file: &'a FileHandle) -> Cow<'a, str> {
        match self {
            Self::FileName => Cow::Borrowed(file.name()),
            Self::Custom(func) => Cow::Owned(func(file)),
        }
    }
}

/// Снимок атрибутов файла для сортировки без повторных обращений к ФС.
///
/// Заполняется один раз при листинге (например, из [`FileStat`](crate::FileStat)
/// и уже отформатированных ячеек таблицы); [`FileComparator::compare_keys`]
/// сравнивает два снимка по тем же правилам, что и [`FileComparator::compare`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FileSortKey {
    /// Отображаемое имя файла (`nameFunc`).
    pub name: String,
    /// Является ли файл каталогом (`isDirectory`).
    pub is_directory: bool,
    /// Размер в байтах (`getSize`); `-1` — неизвестен.
    pub size: i64,
    /// Дата модификации в миллисекундах эпохи (`getDate`).
    pub date: i64,
    /// Расширение без точки (`getExtension`).
    pub extension: Option<String>,
    /// Права файла как целое (`getPermissions().getIntValue()`).
    pub permissions: i32,
    /// Владелец (`getOwner`).
    pub owner: Option<String>,
    /// Группа (`getGroup`).
    pub group: Option<String>,
}

/// Компаратор файлов (`FileComparator` Java-оригинала).
///
/// По умолчанию используется критерий, переданный в [`FileComparator::new`],
/// режим [`Mode::Natural`] и имя файла из [`File::name`](crate::file::File::name).
/// Режим и функцию имени можно переопределить [`FileComparator::with_mode`] и
/// [`FileComparator::with_name_func`].
pub struct FileComparator {
    criterion: Criterion,
    ascending: bool,
    directories_first: bool,
    mode: Mode,
    name_source: NameSource,
}

impl FileComparator {
    /// Создаёт компаратор с критерием, направлением и правилом каталогов
    /// (`new FileComparator(...)` без локали).
    #[must_use]
    pub const fn new(criterion: Criterion, ascending: bool, directories_first: bool) -> Self {
        Self {
            criterion,
            ascending,
            directories_first,
            mode: Mode::Natural,
            name_source: NameSource::FileName,
        }
    }

    /// Задаёт режим сравнения имён.
    #[must_use]
    pub const fn with_mode(mut self, mode: Mode) -> Self {
        self.mode = mode;
        self
    }

    /// Задаёт функцию, возвращающую отображаемое имя файла для сортировки
    /// (`nameFunc` Java-оригинала).
    #[must_use]
    pub fn with_name_func<F>(mut self, name_func: F) -> Self
    where
        F: Fn(&FileHandle) -> String + Send + Sync + 'static,
    {
        self.name_source = NameSource::Custom(Box::new(name_func));
        self
    }

    /// Собирает снимок атрибутов файла для последующего [`Self::compare_keys`].
    #[must_use]
    pub fn key_of(&self, file: &FileHandle) -> FileSortKey {
        let owner = if file.can_get_owner() { file.owner().map(str::to_owned) } else { None };
        let group = if file.can_get_group() { file.group().map(str::to_owned) } else { None };
        FileSortKey {
            name: self.name_source.name(file).into_owned(),
            is_directory: file.is_directory(),
            size: file.size(),
            date: file.date(),
            extension: file.extension().map(str::to_owned),
            permissions: file.permissions().int_value(),
            owner,
            group,
        }
    }

    /// Сравнивает два заранее собранных снимка атрибутов (`compare` без
    /// повторных обращений к ФС).
    #[must_use]
    pub fn compare_keys(&self, first: &FileSortKey, second: &FileSortKey) -> Ordering {
        if self.directories_first {
            if first.is_directory && !second.is_directory {
                return Ordering::Less;
            }
            if second.is_directory && !first.is_directory {
                return Ordering::Greater;
            }
        }

        let ordering = match self.criterion {
            Criterion::Size => compare_sizes(first, second),
            Criterion::Date => first.date.cmp(&second.date),
            Criterion::Permissions => first.permissions.cmp(&second.permissions),
            Criterion::Extension => {
                compare_ignore_case(first.extension.as_deref(), second.extension.as_deref())
            }
            Criterion::Owner => {
                compare_ignore_case(first.owner.as_deref(), second.owner.as_deref())
            }
            Criterion::Group => {
                compare_ignore_case(first.group.as_deref(), second.group.as_deref())
            }
            Criterion::Name => Ordering::Equal,
        };

        let ordering = if ordering == Ordering::Equal {
            self.compare_by_filename(first, second)
        } else {
            ordering
        };
        if self.ascending { ordering } else { ordering.reverse() }
    }

    /// Сравнивает два файла (`Comparator.compare`).
    #[must_use]
    pub fn compare(&self, file1: &FileHandle, file2: &FileHandle) -> Ordering {
        self.compare_keys(&self.key_of(file1), &self.key_of(file2))
    }

    /// Сортирует срез файлов по этому компаратору.
    pub fn sort(&self, files: &mut [FileHandle]) {
        files.sort_by(|first, second| self.compare(first, second));
    }

    fn compare_by_filename(&self, first: &FileSortKey, second: &FileSortKey) -> Ordering {
        if self.mode == Mode::Natural
            && let Some(ordering) = compare_natural(&first.name, &second.name)
        {
            return ordering;
        }
        java_string_compare(&first.name, &second.name)
    }
}

fn compare_sizes(first: &FileSortKey, second: &FileSortKey) -> Ordering {
    let size1 = if first.is_directory { 0 } else { first.size };
    let size2 = if second.is_directory { 0 } else { second.size };
    let value1 = if size1 == -1 { i64::MAX } else { size1 };
    let value2 = if size2 == -1 { i64::MAX } else { size2 };
    value1.cmp(&value2)
}

/// Естественное сравнение имён по первому числу (`Mode.NATURAL`).
///
/// Возвращает `Some(ordering)`, только если оба имени содержат число с
/// одинаковым префиксом; иначе `None` — вызывающий использует обычное
/// сравнение строк.
fn compare_natural(name1: &str, name2: &str) -> Option<Ordering> {
    let (start1, digits1) = first_number(name1)?;
    let (start2, digits2) = first_number(name2)?;
    if name1[..start1] != name2[..start2] {
        return None;
    }
    let trimmed1 = digits1.trim_start_matches('0');
    let trimmed2 = digits2.trim_start_matches('0');
    if trimmed1.len() != trimmed2.len() {
        return Some(trimmed1.len().cmp(&trimmed2.len()));
    }
    match trimmed1.cmp(trimmed2) {
        Ordering::Equal => None,
        ordering => Some(ordering),
    }
}

/// Находит первое слово из ASCII-цифр (`\d+` Java) и его позицию в строке.
fn first_number(name: &str) -> Option<(usize, &str)> {
    let start = name.find(|ch: char| ch.is_ascii_digit())?;
    let rest = &name[start..];
    let len = rest.find(|ch: char| !ch.is_ascii_digit()).unwrap_or(rest.len());
    Some((start, &rest[..len]))
}

/// Сравнение `StringUtils.compareIgnoreCase`: `None` меньше любого значения.
fn compare_ignore_case(first: Option<&str>, second: Option<&str>) -> Ordering {
    match (first, second) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (Some(first), Some(second)) => compare_to_ignore_case(first, second),
    }
}

fn compare_to_ignore_case(first: &str, second: &str) -> Ordering {
    let mut first_chars = first.chars();
    let mut second_chars = second.chars();
    loop {
        match (first_chars.next(), second_chars.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(first_char), Some(second_char)) => {
                let first_upper = upper_char(first_char);
                let second_upper = upper_char(second_char);
                if first_upper != second_upper {
                    let first_lower = lower_char(first_upper);
                    let second_lower = lower_char(second_upper);
                    if first_lower != second_lower {
                        return first_lower.cmp(&second_lower);
                    }
                }
            }
        }
    }
}

/// Односимвольное отображение в верхний регистр (как `Character.toUpperCase`).
fn upper_char(ch: char) -> char {
    let mut upper = ch.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(result), None) => result,
        _ => ch,
    }
}

/// Односимвольное отображение в нижний регистр (как `Character.toLowerCase`).
fn lower_char(ch: char) -> char {
    let mut lower = ch.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(result), None) => result,
        _ => ch,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file_url::FileUrl;
    use crate::permissions::SimpleFilePermissions;
    use crate::scheme::SchemeRegistry;
    use crate::test_support::CountingFile;
    use std::sync::Arc;

    fn url(name: &str) -> FileUrl {
        let registry = SchemeRegistry::with_builtin_handlers("");
        FileUrl::parse(&format!("ftp://host/dir/{name}"), &registry).expect("url")
    }

    fn make(name: &str, configure: impl FnOnce(CountingFile) -> CountingFile) -> FileHandle {
        FileHandle::new(Arc::new(configure(CountingFile::new(url(name), true))))
    }

    fn handle(name: &str) -> FileHandle {
        make(name, |file| file.with_directory(false))
    }

    fn sorted(comparator: &FileComparator, files: &[FileHandle]) -> Vec<String> {
        let mut files = files.to_vec();
        comparator.sort(&mut files);
        files.iter().map(|file| file.name().to_owned()).collect()
    }

    #[test]
    fn criterion_and_mode__constructors__match_java() {
        assert_eq!(Mode::from_lexicographic(true), Mode::Lexicographic);
        assert_eq!(Mode::from_lexicographic(false), Mode::Natural);
        let comparator = FileComparator::new(Criterion::Name, true, false);
        assert_eq!(comparator.compare(&handle("a.txt"), &handle("b.txt")), Ordering::Less);
    }

    #[test]
    fn compare__name_ascending_and_descending__orders_names() {
        let files = [handle("b.txt"), handle("a.txt"), handle("c.txt")];
        let ascending = FileComparator::new(Criterion::Name, true, false);
        assert_eq!(sorted(&ascending, &files), ["a.txt", "b.txt", "c.txt"]);
        let descending = FileComparator::new(Criterion::Name, false, false);
        assert_eq!(sorted(&descending, &files), ["c.txt", "b.txt", "a.txt"]);
    }

    #[test]
    fn compare__directories_first__puts_folders_first_in_both_directions() {
        let files = [
            make("b.txt", |file| file.with_directory(false)),
            make("adir", |file| file.with_directory(true)),
            make("a.txt", |file| file.with_directory(false)),
        ];
        let ascending = FileComparator::new(Criterion::Name, true, true);
        assert_eq!(sorted(&ascending, &files), ["adir", "a.txt", "b.txt"]);
        let descending = FileComparator::new(Criterion::Name, false, true);
        assert_eq!(sorted(&descending, &files), ["adir", "b.txt", "a.txt"]);
        // Оба каталога — обычное сравнение по критерию.
        let dirs = [
            make("dirb", |file| file.with_directory(true)),
            make("dira", |file| file.with_directory(true)),
        ];
        assert_eq!(sorted(&ascending, &dirs), ["dira", "dirb"]);
    }

    #[test]
    fn compare__natural_mode__sorts_numbers_by_value() {
        let files = [handle("20_test"), handle("60_test"), handle("201_test")];
        let natural = FileComparator::new(Criterion::Name, true, false);
        assert_eq!(sorted(&natural, &files), ["20_test", "60_test", "201_test"]);
        let lexicographic = natural.with_mode(Mode::Lexicographic);
        assert_eq!(sorted(&lexicographic, &files), ["201_test", "20_test", "60_test"]);
    }

    #[test]
    fn compare__natural_mode_edge_cases__fall_back_to_name_compare() {
        let natural = FileComparator::new(Criterion::Name, true, false);
        // Разные префиксы/числа только у одного/ведущие нули/все нули.
        assert_eq!(natural.compare(&handle("a2"), &handle("b1")), Ordering::Less);
        assert_eq!(natural.compare(&handle("file1"), &handle("other")), Ordering::Less);
        assert_eq!(natural.compare(&handle("file01"), &handle("file1")), Ordering::Less);
        assert_eq!(natural.compare(&handle("file0"), &handle("file00")), Ordering::Less);
        assert_eq!(natural.compare(&handle("file12a"), &handle("file9z")), Ordering::Greater);
        // Нет цифр — обычное сравнение.
        assert_eq!(natural.compare(&handle("alpha"), &handle("beta")), Ordering::Less);
        // Одинаковое число с разными ведущими нулями — обычное сравнение строк.
        assert_eq!(natural.compare(&handle("f2"), &handle("f002")), Ordering::Greater);
        assert_eq!(natural.compare(&handle("same"), &handle("same")), Ordering::Equal);
    }

    #[test]
    fn compare__size_criterion__treats_directories_as_zero_and_unknown_as_max() {
        let comparator = FileComparator::new(Criterion::Size, true, false);
        let small = make("small", |file| file.with_directory(false).with_size(10));
        let big = make("big", |file| file.with_directory(false).with_size(100));
        let unknown = make("unknown", |file| file.with_directory(false).with_size(-1));
        let dir = make("zdir", |file| file.with_directory(true));
        let dir_with_size = make("asize", |file| file.with_directory(true).with_size(500));

        let mut files = vec![unknown, small, dir, big, dir_with_size];
        comparator.sort(&mut files);
        let names: Vec<String> = files.iter().map(|file| file.name().to_owned()).collect();
        assert_eq!(names, ["asize", "zdir", "small", "big", "unknown"]);
        // Равные размеры (0 у каталогов) — сравнение по имени.
        let dir_a = make("asize", |file| file.with_directory(true).with_size(500));
        let dir_b = make("zdir", |file| file.with_directory(true));
        assert_eq!(comparator.compare(&dir_a, &dir_b), Ordering::Less);
    }

    #[test]
    fn compare__date_criterion__orders_by_date_and_falls_back_to_name() {
        let comparator = FileComparator::new(Criterion::Date, true, false);
        let old = Arc::new(CountingFile::new(url("old"), true).with_directory(false));
        old.set_date(100);
        let new = Arc::new(CountingFile::new(url("new"), true).with_directory(false));
        new.set_date(200);
        let old = FileHandle::new(old);
        let new = FileHandle::new(new);
        assert_eq!(comparator.compare(&old, &new), Ordering::Less);
        let same_a = Arc::new(CountingFile::new(url("a"), true).with_directory(false));
        same_a.set_date(100);
        let same_b = Arc::new(CountingFile::new(url("b"), true).with_directory(false));
        same_b.set_date(100);
        assert_eq!(
            comparator.compare(&FileHandle::new(same_a), &FileHandle::new(same_b)),
            Ordering::Less
        );
    }

    #[test]
    fn compare__permissions_criterion__orders_by_int_value() {
        let comparator = FileComparator::new(Criterion::Permissions, true, false);
        let first = make("low", |file| {
            file.with_directory(false)
                .with_permissions(SimpleFilePermissions::with_mask(0o600, 0o777))
        });
        let second = make("high", |file| {
            file.with_directory(false)
                .with_permissions(SimpleFilePermissions::with_mask(0o755, 0o777))
        });
        let equal = make("zlow", |file| {
            file.with_directory(false)
                .with_permissions(SimpleFilePermissions::with_mask(0o600, 0o777))
        });
        assert_eq!(comparator.compare(&first, &second), Ordering::Less);
        assert_eq!(comparator.compare(&second, &first), Ordering::Greater);
        assert_eq!(comparator.compare(&first, &equal), Ordering::Less);
    }

    #[test]
    fn compare__extension_criterion__compares_case_insensitively() {
        let comparator = FileComparator::new(Criterion::Extension, true, false);
        let files = [handle("b.TXT"), handle("a.txt"), handle("c.md")];
        assert_eq!(sorted(&comparator, &files), ["c.md", "a.txt", "b.TXT"]);
        // Нет расширения — меньше любого расширения.
        assert_eq!(comparator.compare(&handle("noext"), &handle("a.a")), Ordering::Less);
    }

    #[test]
    fn compare__owner_and_group_criteria__handle_none_and_case() {
        let owner_comparator = FileComparator::new(Criterion::Owner, true, false);
        let alice = make("first", |file| file.with_directory(false).with_owner(Some("alice")));
        let bob = make("second", |file| file.with_directory(false).with_owner(Some("Bob")));
        let no_owner = make("none", |file| file.with_directory(false).with_owner(None));
        assert_eq!(owner_comparator.compare(&alice, &bob), Ordering::Less);
        assert_eq!(owner_comparator.compare(&no_owner, &alice), Ordering::Less);
        assert_eq!(owner_comparator.compare(&alice, &no_owner), Ordering::Greater);
        assert_eq!(owner_comparator.compare(&no_owner, &no_owner), Ordering::Equal);

        let group_comparator = FileComparator::new(Criterion::Group, true, false);
        let staff = make("ga", |file| file.with_directory(false).with_group(Some("Staff")));
        let staff_lower = make("gb", |file| file.with_directory(false).with_group(Some("staff")));
        let zeta = make("gc", |file| file.with_directory(false).with_group(Some("zeta")));
        // Регистр игнорируется, при равенстве — сравнение имён ("ga" < "gb").
        assert_eq!(group_comparator.compare(&staff, &staff_lower), Ordering::Less);
        assert_eq!(group_comparator.compare(&staff_lower, &zeta), Ordering::Less);
    }

    #[test]
    fn compare__custom_name_func__uses_display_name() {
        let comparator = FileComparator::new(Criterion::Name, true, false)
            .with_name_func(|file| file.name().chars().rev().collect());
        assert_eq!(comparator.compare(&handle("abc"), &handle("abd")), Ordering::Less);
    }

    #[test]
    fn compare__equal_names__returns_equal() {
        let comparator = FileComparator::new(Criterion::Name, true, false);
        assert_eq!(comparator.compare(&handle("same.txt"), &handle("same.txt")), Ordering::Equal);
    }

    #[test]
    fn compare_to_ignore_case__ascii_and_unicode__folds_case() {
        assert_eq!(compare_ignore_case(None, None), Ordering::Equal);
        assert_eq!(compare_ignore_case(None, Some("a")), Ordering::Less);
        assert_eq!(compare_ignore_case(Some("a"), None), Ordering::Greater);
        assert_eq!(compare_ignore_case(Some("a"), Some("a")), Ordering::Equal);
        assert_eq!(compare_to_ignore_case("abc", "ABC"), Ordering::Equal);
        assert_eq!(compare_to_ignore_case("abc", "abd"), Ordering::Less);
        assert_eq!(compare_to_ignore_case("abc", "ab"), Ordering::Greater);
        assert_eq!(compare_to_ignore_case("É", "é"), Ordering::Equal);
        assert_eq!(compare_to_ignore_case("ß", "ß"), Ordering::Equal);
        // Многобуквенное преобразование (ß -> SS) не применяется на уровне char.
        assert_eq!(upper_char('ß'), 'ß');
        assert_eq!(upper_char('a'), 'A');
        assert_eq!(lower_char('A'), 'a');
        assert_eq!(lower_char('ß'), 'ß');
    }

    #[test]
    fn key_of_and_compare_keys__match_file_compare_without_io() {
        let comparator = FileComparator::new(Criterion::Owner, true, true);
        let alice = make("b", |file| {
            file.with_directory(false).with_owner(Some("alice")).with_group(Some("g1")).with_size(5)
        });
        let bob = make("a", |file| {
            file.with_directory(false).with_owner(Some("Bob")).with_group(Some("g2")).with_size(9)
        });
        let dir = make("dir", |file| file.with_directory(true).with_size(100));
        let key_alice = comparator.key_of(&alice);
        let key_bob = comparator.key_of(&bob);
        let key_dir = comparator.key_of(&dir);
        assert_eq!(key_alice.name, "b");
        assert_eq!(key_alice.owner.as_deref(), Some("alice"));
        assert_eq!(key_alice.group.as_deref(), Some("g1"));
        assert_eq!(key_alice.size, 5);
        assert!(!key_alice.is_directory);
        assert_eq!(comparator.compare_keys(&key_alice, &key_bob), Ordering::Less);
        // Каталоги первыми независимо от критерия.
        assert_eq!(comparator.compare_keys(&key_dir, &key_alice), Ordering::Less);
        assert_eq!(comparator.compare_keys(&key_alice, &key_dir), Ordering::Greater);
        // Владелец None меньше любого; группы и расширения сравниваются без регистра.
        let mut no_owner = key_alice.clone();
        no_owner.owner = None;
        assert_eq!(comparator.compare_keys(&no_owner, &key_alice), Ordering::Less);
        let group_cmp = FileComparator::new(Criterion::Group, true, false);
        let mut upper = key_alice.clone();
        upper.group = Some("G1".to_owned());
        assert_eq!(group_cmp.compare_keys(&upper, &key_alice), Ordering::Equal);
        // DummyFile без владельца/группы: can_get_owner/can_get_group == false.
        let dummy = FileHandle::new(Arc::new(crate::file::DummyFile::new(url("dummy"))));
        let dummy_key = comparator.key_of(&dummy);
        assert_eq!(dummy_key.owner, None);
        assert_eq!(dummy_key.group, None);
        assert_eq!(dummy_key.size, -1);
    }
}
