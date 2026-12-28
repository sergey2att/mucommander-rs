//! Фильтры файлов порта muCommander — порт `commons-file/filter` (этап 4.7).
//!
//! 37 классов Java-оригинала сведены к набору предикатов и комбинаторов:
//!
//! - [`StringFilter`] — строковые критерии по [`Criterion::Name`] (имя файла,
//!   бывшие `*FilenameFilter`) и [`Criterion::Path`] (абсолютный путь, бывшие
//!   `*PathFilter`): [`StringFilter::equals`], [`StringFilter::starts_with`],
//!   [`StringFilter::ends_with`], [`StringFilter::contains`],
//!   [`StringFilter::extension`], [`StringFilter::regex`];
//! - [`AttributeFilter`] — атрибуты файла (`AttributeFileFilter`):
//!   [`FileAttribute`] — каталог, файл, просматриваемый, архив, симлинк,
//!   скрытый, корень, системный;
//! - [`OperationFilter`] — поддержка [`FileOperation`]
//!   (`FileOperationFilter`);
//! - [`SizeFilter`] и [`DateFilter`] — размер и дата модификации с
//!   [`Comparison`] (отдельных классов в Java-оригинале не было, добавлены по
//!   плану этапа);
//! - [`PassThroughFilter`] — пропускает всё (`PassThroughFileFilter`);
//! - комбинаторы [`AndFilter`], [`OrFilter`] (`ChainedFileFilter` +
//!   `AndFileFilter`/`OrFileFilter`) и [`NotFilter`].
//!
//! Общий контракт — трейт [`FileFilter`]: [`FileFilter::accept`] (без учёта
//! инверсии), [`FileFilter::reject`] (отрицание `accept`),
//! [`FileFilter::matches`] (с учётом [`FileFilter::is_inverted`], как `match`
//! в Java), пакетные `filter_files`/`matches_all`/`accepts_all`/`rejects_all` и
//! [`ls`] — аналог перегрузок `AbstractFile.ls(FileFilter)`.
//!
//! Отличия от Java-оригинала:
//!
//! - инверсия и чувствительность к регистру задаются при создании фильтра:
//!   Java-сеттеры (`setInverted`, `setCaseSensitive`, `setAttribute`,
//!   `setFileOperation`) не портированы;
//! - `ChainedFileFilter` неизменяем после создания: `addFileFilter`/
//!   `removeFileFilter`/`getFileFilterIterator` заменены конструктором и
//!   [`AndFilter::filters`]/[`AndFilter::is_empty`] (и аналогично у
//!   [`OrFilter`]); `FileSet`-перегрузки не портированы — в Rust файлы
//!   передаются срезом `&[FileHandle]` (перегрузки `match`/`accept`/`reject`
//!   для массивов названы `matches_all`/`accepts_all`/`rejects_all`);
//! - Java-несогласованность `AbstractCriterionFilter.filter(C[])` и
//!   `AbstractFileFilter.filter(FileSet)` (они игнорировали `inverted`) не
//!   воспроизведена: все пакетные методы учитывают инверсию через `matches`;
//! - пустые `AndFilter` и `OrFilter`, как и в Java, принимают всё;
//! - `Regexp*Filter` использует крейт `regex` (полное совпадение через
//!   `\A(?:…)\z`): нет обратных ссылок и lookaround Java-регулярок;
//!   нечувствительность к регистру Unicode-полная (Java `CASE_INSENSITIVE`
//!   без `UNICODE_CASE` — только ASCII); невалидное выражение возвращает
//!   [`FilterError`] вместо `PatternSyntaxException`;
//! - [`ls`] фильтрует после `children()`, как базовая реализация
//!   `AbstractFile`; ранняя фильтрация по имени в `LocalFile`/`UNCFile` не
//!   перенесена (бэклог);
//! - пользовательского синтаксиса фильтров в `commons-file/filter` нет
//!   (операторы выбора файлов в GUI — фаза 11): сохранять было нечего.
#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

use std::fmt;

use mc_util::string::{ends_with_ignore_case, equals, starts_with_ignore_case};
use mc_vfs::{FileError, FileHandle, FileOperation};
use regex::{Regex, RegexBuilder};

/// Ошибка построения фильтра (некорректное регулярное выражение).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterError {
    pattern: String,
    message: String,
}

impl FilterError {
    /// Исходное регулярное выражение.
    #[must_use]
    pub fn pattern(&self) -> &str {
        &self.pattern
    }

    /// Сообщение движка регулярных выражений.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for FilterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid regular expression '{}': {}", self.pattern, self.message)
    }
}

impl std::error::Error for FilterError {}

/// Часть файла, по которой проверяется строковый критерий.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Criterion {
    /// Имя файла (`getName`); бывшие `*FilenameFilter`.
    Name,
    /// Абсолютный путь (`getPath`); бывшие `*PathFilter`.
    Path,
}

/// Атрибут файла (`AttributeFileFilter.FileAttribute`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileAttribute {
    /// Каталог (`isDirectory`).
    Directory,
    /// Обычный файл, т.е. не каталог (`!isDirectory`).
    File,
    /// Просматриваемый файл (`isBrowsable`): каталог или архив.
    Browsable,
    /// Архив (`isArchive`).
    Archive,
    /// Символическая ссылка (`isSymlink`).
    Symlink,
    /// Скрытый файл (`isHidden`).
    Hidden,
    /// Корневой каталог (`isRoot`).
    Root,
    /// Системный файл (`isSystem`).
    System,
}

/// Операция сравнения для [`SizeFilter`]/[`DateFilter`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Comparison {
    /// Меньше (`<`).
    Less,
    /// Меньше или равно (`<=`).
    LessOrEqual,
    /// Равно (`=`).
    Equal,
    /// Не равно (`!=`).
    NotEqual,
    /// Больше или равно (`>=`).
    GreaterOrEqual,
    /// Больше (`>`).
    Greater,
}

impl Comparison {
    /// Сравнивает `left` с `right` выбранной операцией.
    #[must_use]
    pub const fn matches(self, left: i64, right: i64) -> bool {
        match self {
            Self::Less => left < right,
            Self::LessOrEqual => left <= right,
            Self::Equal => left == right,
            Self::NotEqual => left != right,
            Self::GreaterOrEqual => left >= right,
            Self::Greater => left > right,
        }
    }
}

/// Фильтр файлов (`FileFilter` Java-оригинала).
///
/// `accept`/`reject` не зависят от инверсии; `matches` — зависит (в Java это
/// метод `match`, переименованный из-за ключевого слова Rust).
pub trait FileFilter: Send + Sync + fmt::Debug {
    /// Принимает ли фильтр файл без учёта инверсии (`accept`).
    fn accept(&self, file: &FileHandle) -> bool;

    /// Работает ли фильтр в инвертированном режиме (`isInverted`).
    fn is_inverted(&self) -> bool;

    /// Отклоняет ли фильтр файл без учёта инверсии (`reject`).
    fn reject(&self, file: &FileHandle) -> bool {
        !self.accept(file)
    }

    /// Подходит ли файл с учётом инверсии (`match`).
    fn matches(&self, file: &FileHandle) -> bool {
        if self.is_inverted() { self.reject(file) } else { self.accept(file) }
    }

    /// Оставляет файлы, подходящие по [`Self::matches`] (`filter`).
    fn filter_files(&self, files: &[FileHandle]) -> Vec<FileHandle> {
        files.iter().filter(|file| self.matches(file)).cloned().collect()
    }

    /// Все ли файлы подходят по [`Self::matches`] (`match(AbstractFile[])`).
    fn matches_all(&self, files: &[FileHandle]) -> bool {
        files.iter().all(|file| self.matches(file))
    }

    /// Все ли файлы приняты по [`Self::accept`] (`accept(AbstractFile[])`).
    fn accepts_all(&self, files: &[FileHandle]) -> bool {
        files.iter().all(|file| self.accept(file))
    }

    /// Все ли файлы отклонены по [`Self::reject`] (`reject(AbstractFile[])`).
    fn rejects_all(&self, files: &[FileHandle]) -> bool {
        files.iter().all(|file| self.reject(file))
    }
}

/// Строковый критерий файла (`StringCriterionFilter` Java-оригинала).
///
/// Объединяет бывшие `*FilenameFilter`/`*PathFilter` с операциями
/// `Equals`/`StartsWith`/`EndsWith`/`Contains`/`Extension`/`Regexp`.
#[derive(Debug)]
pub struct StringFilter {
    target: Criterion,
    matcher: StringMatcher,
    case_sensitive: bool,
    inverted: bool,
}

#[derive(Debug)]
enum StringMatcher {
    Equals(String),
    StartsWith(String),
    EndsWith(String),
    Contains(String),
    Extensions(Vec<String>),
    Regex { pattern: String, regex: Regex },
}

impl StringFilter {
    /// Проверка равенства критерия строке (`EqualsFilenameFilter`/
    /// `EqualsPathFilter`).
    #[must_use]
    pub fn equals(target: Criterion, value: &str, case_sensitive: bool, inverted: bool) -> Self {
        Self::with_matcher(
            target,
            StringMatcher::Equals(value.to_owned()),
            case_sensitive,
            inverted,
        )
    }

    /// Проверка начала критерия (`StartsWithFilenameFilter`/
    /// `StartsWithPathFilter`).
    #[must_use]
    pub fn starts_with(
        target: Criterion,
        value: &str,
        case_sensitive: bool,
        inverted: bool,
    ) -> Self {
        Self::with_matcher(
            target,
            StringMatcher::StartsWith(value.to_owned()),
            case_sensitive,
            inverted,
        )
    }

    /// Проверка окончания критерия (`EndsWithFilenameFilter`/
    /// `EndsWithPathFilter`).
    #[must_use]
    pub fn ends_with(target: Criterion, value: &str, case_sensitive: bool, inverted: bool) -> Self {
        Self::with_matcher(
            target,
            StringMatcher::EndsWith(value.to_owned()),
            case_sensitive,
            inverted,
        )
    }

    /// Проверка вхождения подстроки (`ContainsFilenameFilter`/
    /// `ContainsPathFilter`).
    #[must_use]
    pub fn contains(target: Criterion, value: &str, case_sensitive: bool, inverted: bool) -> Self {
        Self::with_matcher(
            target,
            StringMatcher::Contains(value.to_owned()),
            case_sensitive,
            inverted,
        )
    }

    /// Проверка окончания на одно из расширений (`ExtensionFilenameFilter`/
    /// `ExtensionPathFilter`); точка в расширении указывается явно
    /// (`".txt"`).
    #[must_use]
    pub fn extension(
        target: Criterion,
        extensions: &[&str],
        case_sensitive: bool,
        inverted: bool,
    ) -> Self {
        let extensions = extensions.iter().map(|extension| (*extension).to_owned()).collect();
        Self::with_matcher(target, StringMatcher::Extensions(extensions), case_sensitive, inverted)
    }

    /// Полное совпадение с регулярным выражением (`RegexpFilenameFilter`/
    /// `RegexpPathFilter`).
    ///
    /// # Errors
    ///
    /// [`FilterError`], если синтаксис выражения неверен.
    pub fn regex(
        target: Criterion,
        pattern: &str,
        case_sensitive: bool,
        inverted: bool,
    ) -> Result<Self, FilterError> {
        let anchored = format!("\\A(?:{pattern})\\z");
        let regex =
            RegexBuilder::new(&anchored).case_insensitive(!case_sensitive).build().map_err(
                |error| FilterError { pattern: pattern.to_owned(), message: error.to_string() },
            )?;
        Ok(Self::with_matcher(
            target,
            StringMatcher::Regex { pattern: pattern.to_owned(), regex },
            case_sensitive,
            inverted,
        ))
    }

    const fn with_matcher(
        target: Criterion,
        matcher: StringMatcher,
        case_sensitive: bool,
        inverted: bool,
    ) -> Self {
        Self { target, matcher, case_sensitive, inverted }
    }

    /// Часть файла, по которой проверяется критерий.
    #[must_use]
    pub const fn target(&self) -> Criterion {
        self.target
    }

    /// Учитывается ли регистр (`isCaseSensitive`).
    #[must_use]
    pub const fn case_sensitive(&self) -> bool {
        self.case_sensitive
    }

    /// Исходное регулярное выражение (`getRegularExpression`); `None` для
    /// остальных критериев.
    #[must_use]
    pub fn regular_expression(&self) -> Option<&str> {
        match &self.matcher {
            StringMatcher::Regex { pattern, .. } => Some(pattern),
            _ => None,
        }
    }

    /// Принимает ли критерий строку без учёта инверсии (`accept(String)`).
    #[must_use]
    pub fn accept_value(&self, value: &str) -> bool {
        let case_sensitive = self.case_sensitive;
        match &self.matcher {
            StringMatcher::Equals(pattern) => {
                if case_sensitive {
                    value == pattern
                } else {
                    equals(Some(value), Some(pattern), false)
                }
            }
            StringMatcher::StartsWith(pattern) => {
                if case_sensitive {
                    value.starts_with(pattern)
                } else {
                    starts_with_ignore_case(value, pattern)
                }
            }
            StringMatcher::EndsWith(pattern) => {
                if case_sensitive {
                    value.ends_with(pattern)
                } else {
                    ends_with_ignore_case(value, pattern)
                }
            }
            StringMatcher::Contains(pattern) => {
                if case_sensitive {
                    value.contains(pattern)
                } else {
                    value.to_lowercase().contains(&pattern.to_lowercase())
                }
            }
            StringMatcher::Extensions(extensions) => extensions.iter().any(|extension| {
                if case_sensitive {
                    value.ends_with(extension)
                } else {
                    ends_with_ignore_case(value, extension)
                }
            }),
            StringMatcher::Regex { regex, .. } => regex.is_match(value),
        }
    }

    /// Принимает ли критерий строку с учётом инверсии (`match(String)`).
    #[must_use]
    pub fn matches_value(&self, value: &str) -> bool {
        if self.inverted { !self.accept_value(value) } else { self.accept_value(value) }
    }

    /// Отклоняет ли критерий строку без учёта инверсии (`reject(String)`).
    #[must_use]
    pub fn reject_value(&self, value: &str) -> bool {
        !self.accept_value(value)
    }

    /// Оставляет строки, подходящие по [`Self::matches_value`] (`filter(C[])`,
    /// с учётом инверсии, в отличие от Java-оригинала).
    #[must_use]
    pub fn filter_values(&self, values: &[String]) -> Vec<String> {
        values.iter().filter(|value| self.matches_value(value)).cloned().collect()
    }
}

impl FileFilter for StringFilter {
    fn accept(&self, file: &FileHandle) -> bool {
        match self.target {
            Criterion::Name => self.accept_value(file.name()),
            Criterion::Path => self.accept_value(&file.path()),
        }
    }

    fn is_inverted(&self) -> bool {
        self.inverted
    }
}

/// Фильтр по атрибуту файла (`AttributeFileFilter`).
#[derive(Debug)]
pub struct AttributeFilter {
    attribute: FileAttribute,
    inverted: bool,
}

impl AttributeFilter {
    /// Создаёт фильтр по атрибуту с заданной инверсией.
    #[must_use]
    pub const fn new(attribute: FileAttribute, inverted: bool) -> Self {
        Self { attribute, inverted }
    }

    /// Проверяемый атрибут (`getAttribute`).
    #[must_use]
    pub const fn attribute(&self) -> FileAttribute {
        self.attribute
    }
}

impl FileFilter for AttributeFilter {
    fn accept(&self, file: &FileHandle) -> bool {
        match self.attribute {
            FileAttribute::Directory => file.is_directory(),
            FileAttribute::File => !file.is_directory(),
            FileAttribute::Browsable => file.is_browsable(),
            FileAttribute::Archive => file.is_archive(),
            FileAttribute::Symlink => file.is_symlink(),
            FileAttribute::Hidden => file.is_hidden(),
            FileAttribute::Root => file.is_root(),
            FileAttribute::System => file.is_system(),
        }
    }

    fn is_inverted(&self) -> bool {
        self.inverted
    }
}

/// Фильтр по поддерживаемой операции (`FileOperationFilter`).
#[derive(Debug)]
pub struct OperationFilter {
    operation: FileOperation,
    inverted: bool,
}

impl OperationFilter {
    /// Создаёт фильтр по операции с заданной инверсией.
    #[must_use]
    pub const fn new(operation: FileOperation, inverted: bool) -> Self {
        Self { operation, inverted }
    }

    /// Проверяемая операция (`getFileOperation`).
    #[must_use]
    pub const fn operation(&self) -> FileOperation {
        self.operation
    }
}

impl FileFilter for OperationFilter {
    fn accept(&self, file: &FileHandle) -> bool {
        file.is_file_operation_supported(self.operation)
    }

    fn is_inverted(&self) -> bool {
        self.inverted
    }
}

/// Фильтр по размеру файла в байтах (в Java-оригинале отсутствовал).
#[derive(Debug)]
pub struct SizeFilter {
    comparison: Comparison,
    bytes: i64,
    inverted: bool,
}

impl SizeFilter {
    /// Создаёт фильтр размера с заданной инверсией.
    #[must_use]
    pub const fn new(comparison: Comparison, bytes: i64, inverted: bool) -> Self {
        Self { comparison, bytes, inverted }
    }

    /// Операция сравнения.
    #[must_use]
    pub const fn comparison(&self) -> Comparison {
        self.comparison
    }

    /// Пороговый размер в байтах.
    #[must_use]
    pub const fn bytes(&self) -> i64 {
        self.bytes
    }
}

impl FileFilter for SizeFilter {
    fn accept(&self, file: &FileHandle) -> bool {
        self.comparison.matches(file.size(), self.bytes)
    }

    fn is_inverted(&self) -> bool {
        self.inverted
    }
}

/// Фильтр по дате модификации в миллисекундах (в Java-оригинале отсутствовал).
#[derive(Debug)]
pub struct DateFilter {
    comparison: Comparison,
    millis: i64,
    inverted: bool,
}

impl DateFilter {
    /// Создаёт фильтр даты с заданной инверсией.
    #[must_use]
    pub const fn new(comparison: Comparison, millis: i64, inverted: bool) -> Self {
        Self { comparison, millis, inverted }
    }

    /// Операция сравнения.
    #[must_use]
    pub const fn comparison(&self) -> Comparison {
        self.comparison
    }

    /// Пороговая дата в миллисекундах (`file.date()`).
    #[must_use]
    pub const fn millis(&self) -> i64 {
        self.millis
    }
}

impl FileFilter for DateFilter {
    fn accept(&self, file: &FileHandle) -> bool {
        self.comparison.matches(file.date(), self.millis)
    }

    fn is_inverted(&self) -> bool {
        self.inverted
    }
}

/// Фильтр, принимающий все файлы (`PassThroughFileFilter`).
#[derive(Debug)]
pub struct PassThroughFilter {
    inverted: bool,
}

impl PassThroughFilter {
    /// Создаёт пропускающий фильтр с заданной инверсией.
    #[must_use]
    pub const fn new(inverted: bool) -> Self {
        Self { inverted }
    }
}

impl FileFilter for PassThroughFilter {
    fn accept(&self, _file: &FileHandle) -> bool {
        true
    }

    fn is_inverted(&self) -> bool {
        self.inverted
    }
}

/// Комбинатор «И» (`AndFileFilter`): файл проходит, если его принимает
/// каждый вложенный фильтр; пустой список принимает всё.
#[derive(Debug)]
pub struct AndFilter {
    filters: Vec<Box<dyn FileFilter>>,
    inverted: bool,
}

impl AndFilter {
    /// Создаёт неинвертированный комбинатор из списка фильтров.
    #[must_use]
    pub fn new(filters: Vec<Box<dyn FileFilter>>) -> Self {
        Self::with_inverted(filters, false)
    }

    /// Создаёт комбинатор из списка фильтров с заданной инверсией.
    #[must_use]
    pub fn with_inverted(filters: Vec<Box<dyn FileFilter>>, inverted: bool) -> Self {
        Self { filters, inverted }
    }

    /// Вложенные фильтры (`getFileFilterIterator`).
    #[must_use]
    pub fn filters(&self) -> &[Box<dyn FileFilter>] {
        &self.filters
    }

    /// Нет ли вложенных фильтров (`isEmpty`).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.filters.is_empty()
    }
}

impl FileFilter for AndFilter {
    fn accept(&self, file: &FileHandle) -> bool {
        self.filters.iter().all(|filter| filter.matches(file))
    }

    fn is_inverted(&self) -> bool {
        self.inverted
    }
}

/// Комбинатор «ИЛИ» (`OrFileFilter`): файл проходит, если его принимает
/// хотя бы один вложенный фильтр; пустой список, как и в Java, принимает всё.
#[derive(Debug)]
pub struct OrFilter {
    filters: Vec<Box<dyn FileFilter>>,
    inverted: bool,
}

impl OrFilter {
    /// Создаёт неинвертированный комбинатор из списка фильтров.
    #[must_use]
    pub fn new(filters: Vec<Box<dyn FileFilter>>) -> Self {
        Self::with_inverted(filters, false)
    }

    /// Создаёт комбинатор из списка фильтров с заданной инверсией.
    #[must_use]
    pub fn with_inverted(filters: Vec<Box<dyn FileFilter>>, inverted: bool) -> Self {
        Self { filters, inverted }
    }

    /// Вложенные фильтры (`getFileFilterIterator`).
    #[must_use]
    pub fn filters(&self) -> &[Box<dyn FileFilter>] {
        &self.filters
    }

    /// Нет ли вложенных фильтров (`isEmpty`).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.filters.is_empty()
    }
}

impl FileFilter for OrFilter {
    fn accept(&self, file: &FileHandle) -> bool {
        self.filters.is_empty() || self.filters.iter().any(|filter| filter.matches(file))
    }

    fn is_inverted(&self) -> bool {
        self.inverted
    }
}

/// Комбинатор «НЕ»: принимает файл, если вложенный фильтр его не пропускает
/// (по результату [`FileFilter::matches`]).
#[derive(Debug)]
pub struct NotFilter {
    inner: Box<dyn FileFilter>,
}

impl NotFilter {
    /// Создаёт отрицание вложенного фильтра.
    #[must_use]
    pub fn new(inner: Box<dyn FileFilter>) -> Self {
        Self { inner }
    }

    /// Вложенный фильтр.
    #[must_use]
    pub fn inner(&self) -> &dyn FileFilter {
        self.inner.as_ref()
    }
}

impl FileFilter for NotFilter {
    fn accept(&self, file: &FileHandle) -> bool {
        !self.inner.matches(file)
    }

    fn is_inverted(&self) -> bool {
        false
    }
}

/// Листинг каталога с фильтром (`AbstractFile.ls(FileFilter)`).
///
/// `None` соответствует `ls(null)`. Фильтрация выполняется после `children()`
/// для каждого ребёнка; ранняя фильтрация по имени до создания `FileHandle`
/// (как в `LocalFile.ls(FilenameFilter)`) не перенесена.
///
/// # Errors
///
/// Ошибка `children()` каталога.
pub fn ls(dir: &FileHandle, filter: Option<&dyn FileFilter>) -> Result<Vec<FileHandle>, FileError> {
    let children = dir.children()?;
    match filter {
        Some(filter) => Ok(filter.filter_files(&children)),
        None => Ok(children),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;
    use std::sync::Arc;

    use mc_testkit::TempDir;
    use mc_vfs::{DummyFile, FileUrl, SchemeRegistry};
    use mc_vfs_local::LocalFile;

    fn registry() -> SchemeRegistry {
        SchemeRegistry::with_builtin_handlers("/home/fixture")
    }

    fn dummy(location: &str) -> FileHandle {
        let url = FileUrl::parse(location, &registry()).expect("parse url");
        FileHandle::new(Arc::new(DummyFile::new(url)))
    }

    fn local(path: &Path) -> FileHandle {
        let location = path.to_str().expect("utf8 path");
        FileHandle::new(Arc::new(LocalFile::from_absolute_location(location).expect("local file")))
    }

    #[test]
    fn filter_error__invalid_regex__reports_pattern_and_message() {
        let error = StringFilter::regex(Criterion::Name, "(", false, false).expect_err("invalid");
        assert_eq!(error.pattern(), "(");
        assert_ne!(error.message(), "");
        let display = format!("{error}");
        assert!(display.contains("invalid regular expression '('"));
        assert!(display.contains(error.message()));
        let as_error: &dyn std::error::Error = &error;
        assert!(as_error.source().is_none());
    }

    #[test]
    fn comparison__each_variant__matches_expected() {
        assert!(Comparison::Less.matches(1, 2));
        assert!(!Comparison::Less.matches(2, 2));
        assert!(Comparison::LessOrEqual.matches(2, 2));
        assert!(!Comparison::LessOrEqual.matches(3, 2));
        assert!(Comparison::Equal.matches(2, 2));
        assert!(!Comparison::Equal.matches(1, 2));
        assert!(Comparison::NotEqual.matches(1, 2));
        assert!(!Comparison::NotEqual.matches(2, 2));
        assert!(Comparison::GreaterOrEqual.matches(2, 2));
        assert!(!Comparison::GreaterOrEqual.matches(1, 2));
        assert!(Comparison::Greater.matches(3, 2));
        assert!(!Comparison::Greater.matches(2, 2));
    }

    #[test]
    fn string_filter__getters__expose_constructor_arguments() {
        let equals = StringFilter::equals(Criterion::Path, "a.txt", true, true);
        assert_eq!(equals.target(), Criterion::Path);
        assert!(equals.case_sensitive());
        assert_eq!(equals.regular_expression(), None);
        let regex = StringFilter::regex(Criterion::Name, "[a-z]+", false, false).expect("regex");
        assert_eq!(regex.target(), Criterion::Name);
        assert!(!regex.case_sensitive());
        assert_eq!(regex.regular_expression(), Some("[a-z]+"));
    }

    #[test]
    fn equals__case_and_unicode__match_expected() {
        let sensitive = StringFilter::equals(Criterion::Name, "Notes.MD", true, false);
        assert!(sensitive.accept_value("Notes.MD"));
        assert!(!sensitive.accept_value("notes.md"));
        let insensitive = StringFilter::equals(Criterion::Name, "readme.txt", false, false);
        assert!(insensitive.accept_value("README.TXT"));
        assert!(insensitive.accept_value("readme.txt"));
        assert!(!insensitive.accept_value("readme"));
        let cyrillic = StringFilter::equals(Criterion::Name, "Заметка", false, false);
        assert!(cyrillic.accept_value("заметка"));
        assert!(!cyrillic.accept_value("заметка2"));
    }

    #[test]
    fn starts_with__case__match_prefix() {
        let insensitive = StringFilter::starts_with(Criterion::Name, "run", false, false);
        assert!(insensitive.accept_value("RUN.sh"));
        assert!(!insensitive.accept_value("xrun"));
        let sensitive = StringFilter::starts_with(Criterion::Name, "Read", true, false);
        assert!(sensitive.accept_value("ReadMe"));
        assert!(!sensitive.accept_value("readme"));
    }

    #[test]
    fn ends_with__case__match_suffix() {
        let insensitive = StringFilter::ends_with(Criterion::Name, ".TXT", false, false);
        assert!(insensitive.accept_value("notes.txt"));
        assert!(!insensitive.accept_value("notes.txt.bak"));
        let sensitive = StringFilter::ends_with(Criterion::Name, ".TXT", true, false);
        assert!(sensitive.accept_value("README.TXT"));
        assert!(!sensitive.accept_value("notes.txt"));
        assert!(StringFilter::ends_with(Criterion::Name, "", true, false).accept_value("anything"));
    }

    #[test]
    fn contains__case_and_empty__match_substring() {
        let insensitive = StringFilter::contains(Criterion::Name, "OTE", false, false);
        assert!(insensitive.accept_value("link-notes.txt"));
        assert!(!insensitive.accept_value("readme.txt"));
        let sensitive = StringFilter::contains(Criterion::Name, "Read", true, false);
        assert!(sensitive.accept_value("ReadMe"));
        assert!(!sensitive.accept_value("readme"));
        assert!(StringFilter::contains(Criterion::Name, "", true, false).accept_value("x"));
        let cyrillic = StringFilter::contains(Criterion::Name, "ЗАМ", false, false);
        assert!(cyrillic.accept_value("заметка.txt"));
    }

    #[test]
    fn extension__single_and_list__match_suffix() {
        let filter =
            StringFilter::extension(Criterion::Name, &[".zip", ".jar", ".war"], false, false);
        assert!(filter.accept_value("test.zip"));
        assert!(filter.accept_value("test.JAR"));
        assert!(!filter.accept_value("test.tar.gz"));
        assert!(!filter.accept_value("test.war.gz"));
        assert!(!filter.accept_value("test"));
        let sensitive = StringFilter::extension(Criterion::Name, &[".txt"], true, false);
        assert!(sensitive.accept_value("a.txt"));
        assert!(!sensitive.accept_value("a.TXT"));
        let empty = StringFilter::extension(Criterion::Name, &[], false, false);
        assert!(!empty.accept_value("anything.txt"));
        let everything = StringFilter::extension(Criterion::Name, &[""], false, false);
        assert!(everything.accept_value("anything"));
        let unicode = StringFilter::extension(Criterion::Name, &[".TXT"], false, false);
        assert!(unicode.accept_value("заметка.txt"));
    }

    #[test]
    fn regex__full_match_and_flags__match_expected() {
        let insensitive =
            StringFilter::regex(Criterion::Name, ".*\\.(txt|md)", false, false).expect("regex");
        assert!(insensitive.accept_value("README.TXT"));
        assert!(insensitive.accept_value("notes.md"));
        assert!(!insensitive.accept_value("notes.md.bak"));
        let sensitive =
            StringFilter::regex(Criterion::Name, "[a-z]+\\.txt", true, false).expect("regex");
        assert!(sensitive.accept_value("empty.txt"));
        assert!(!sensitive.accept_value("README.TXT"));
        let alternation = StringFilter::regex(Criterion::Name, "a|ab", true, false).expect("regex");
        assert!(alternation.accept_value("a"));
        assert!(alternation.accept_value("ab"));
        assert!(!alternation.accept_value("abc"));
        let named = StringFilter::regex(Criterion::Name, "readme", false, false).expect("regex");
        assert!(named.accept_value("README"));
        assert!(!named.accept_value("README2"));
    }

    #[test]
    fn string_filter__inversion_and_filter_values__respect_match_semantics() {
        let filter = StringFilter::equals(Criterion::Name, "notes.md", true, true);
        assert!(filter.accept_value("notes.md"));
        assert!(!filter.reject_value("notes.md"));
        assert!(!filter.matches_value("notes.md"));
        assert!(filter.matches_value("other"));
        assert!(filter.reject_value("other"));
        let values = vec!["notes.md".to_owned(), "other".to_owned()];
        assert_eq!(filter.filter_values(&values), vec!["other".to_owned()]);
        let plain = StringFilter::equals(Criterion::Name, "notes.md", true, false);
        assert_eq!(plain.filter_values(&values), vec!["notes.md".to_owned()]);
        assert!(plain.reject_value("other"));
        assert!(plain.matches_value("notes.md"));
    }

    #[test]
    fn string_filter__file_target__uses_name_or_path() {
        let file = dummy("http://example.com/dir/notes.txt");
        let name = StringFilter::equals(Criterion::Name, "notes.txt", true, false);
        assert!(name.accept(&file));
        assert!(!name.is_inverted());
        assert!(name.matches(&file));
        assert!(!name.reject(&file));
        let path =
            StringFilter::starts_with(Criterion::Path, "http://example.com/dir", true, false);
        assert!(path.accept(&file));
        assert!(!path.accept(&dummy("http://example.com/other/notes.txt")));
        let inverted = StringFilter::equals(Criterion::Name, "notes.txt", true, true);
        assert!(inverted.accept(&file));
        assert!(inverted.is_inverted());
        assert!(!inverted.matches(&file));
        assert!(!inverted.reject(&file));
    }

    #[test]
    fn pass_through__modes__accept_and_match() {
        let file = dummy("http://example.com/file");
        let plain = PassThroughFilter::new(false);
        assert!(plain.accept(&file));
        assert!(!plain.reject(&file));
        assert!(plain.matches(&file));
        assert!(!plain.is_inverted());
        let inverted = PassThroughFilter::new(true);
        assert!(inverted.accept(&file));
        assert!(!inverted.matches(&file));
        assert!(!inverted.reject(&file));
        assert!(inverted.is_inverted());
    }

    #[test]
    fn attribute_filter__directory_file_hidden_browsable_archive__check_flags() {
        let dir = TempDir::new("filter-attr").expect("temp");
        let hidden = dir.path().join(".hidden");
        fs::write(&hidden, b"x").expect("write");
        let file_handle = local(&hidden);
        let dir_handle = local(dir.path());
        let root_handle = local(Path::new("/"));

        let filter = AttributeFilter::new(FileAttribute::Hidden, false);
        assert_eq!(filter.attribute(), FileAttribute::Hidden);
        assert!(filter.accept(&file_handle));
        assert!(!AttributeFilter::new(FileAttribute::Hidden, true).matches(&file_handle));
        assert!(AttributeFilter::new(FileAttribute::Directory, false).accept(&dir_handle));
        assert!(!AttributeFilter::new(FileAttribute::Directory, false).accept(&file_handle));
        assert!(AttributeFilter::new(FileAttribute::File, false).accept(&file_handle));
        assert!(!AttributeFilter::new(FileAttribute::File, false).accept(&dir_handle));
        assert!(AttributeFilter::new(FileAttribute::Browsable, false).accept(&dir_handle));
        assert!(!AttributeFilter::new(FileAttribute::Browsable, false).accept(&file_handle));
        assert!(!AttributeFilter::new(FileAttribute::Archive, false).accept(&file_handle));
        assert!(!AttributeFilter::new(FileAttribute::System, false).accept(&file_handle));
        assert!(AttributeFilter::new(FileAttribute::Root, false).accept(&root_handle));
        assert!(!AttributeFilter::new(FileAttribute::Root, false).accept(&file_handle));
        let inverted = AttributeFilter::new(FileAttribute::Directory, true);
        assert!(inverted.is_inverted());
        assert!(inverted.matches(&file_handle));
    }

    #[cfg(unix)]
    #[test]
    fn attribute_filter__symlink__accepts_link_only() {
        use std::os::unix::fs::symlink;

        let dir = TempDir::new("filter-symlink").expect("temp");
        let target = dir.path().join("target.txt");
        fs::write(&target, b"x").expect("write");
        let link = dir.path().join("link.txt");
        symlink(&target, &link).expect("symlink");
        let filter = AttributeFilter::new(FileAttribute::Symlink, false);
        assert!(filter.accept(&local(&link)));
        assert!(!filter.accept(&local(&target)));
    }

    #[test]
    fn operation_filter__local_file__checks_supported_operation() {
        let dir = TempDir::new("filter-op").expect("temp");
        let file_path = dir.path().join("file.txt");
        fs::write(&file_path, b"x").expect("write");
        let file = local(&file_path);
        let read = OperationFilter::new(FileOperation::ReadFile, false);
        assert_eq!(read.operation(), FileOperation::ReadFile);
        assert!(read.accept(&file));
        assert!(!read.is_inverted());
        assert!(!OperationFilter::new(FileOperation::CopyRemotely, false).accept(&file));
        let inverted = OperationFilter::new(FileOperation::CopyRemotely, true);
        assert!(inverted.is_inverted());
        assert!(inverted.matches(&file));
    }

    #[test]
    fn size_filter__comparison__matches_file_size() {
        let dir = TempDir::new("filter-size").expect("temp");
        let path = dir.path().join("file.txt");
        fs::write(&path, b"hello").expect("write");
        let file = local(&path);
        let equal = SizeFilter::new(Comparison::Equal, 5, false);
        assert_eq!(equal.comparison(), Comparison::Equal);
        assert_eq!(equal.bytes(), 5);
        assert!(equal.accept(&file));
        assert!(!equal.is_inverted());
        assert!(!SizeFilter::new(Comparison::Equal, 4, false).accept(&file));
        assert!(SizeFilter::new(Comparison::Greater, 4, false).accept(&file));
        assert!(!SizeFilter::new(Comparison::Less, 5, false).accept(&file));
        let inverted = SizeFilter::new(Comparison::Equal, 5, true);
        assert!(inverted.is_inverted());
        assert!(!inverted.matches(&file));
    }

    #[test]
    fn date_filter__comparison__matches_file_date() {
        let dir = TempDir::new("filter-date").expect("temp");
        let path = dir.path().join("file.txt");
        fs::write(&path, b"x").expect("write");
        let file = local(&path);
        let timestamp = file.date();
        let equal = DateFilter::new(Comparison::Equal, timestamp, false);
        assert_eq!(equal.comparison(), Comparison::Equal);
        assert_eq!(equal.millis(), timestamp);
        assert!(equal.accept(&file));
        assert!(!equal.is_inverted());
        assert!(DateFilter::new(Comparison::GreaterOrEqual, timestamp, false).accept(&file));
        assert!(DateFilter::new(Comparison::LessOrEqual, timestamp, false).accept(&file));
        assert!(!DateFilter::new(Comparison::Less, timestamp, false).accept(&file));
        assert!(!DateFilter::new(Comparison::Greater, timestamp, false).accept(&file));
        assert!(!DateFilter::new(Comparison::NotEqual, timestamp, false).accept(&file));
        assert!(DateFilter::new(Comparison::NotEqual, timestamp + 1, false).accept(&file));
        let inverted = DateFilter::new(Comparison::Equal, timestamp, true);
        assert!(inverted.is_inverted());
        assert!(!inverted.matches(&file));
    }

    #[test]
    fn and_filter__children_and_empty__match_all() {
        let file = dummy("http://example.com/file.txt");
        let matching = || -> Box<dyn FileFilter> { Box::new(PassThroughFilter::new(false)) };
        let rejecting = || -> Box<dyn FileFilter> {
            Box::new(AttributeFilter::new(FileAttribute::Directory, false))
        };
        let both = AndFilter::new(vec![matching(), matching()]);
        assert!(both.accept(&file));
        assert!(!both.is_inverted());
        assert_eq!(both.filters().len(), 2);
        assert!(!both.is_empty());
        let one_fails = AndFilter::new(vec![matching(), rejecting()]);
        assert!(!one_fails.accept(&file));
        let empty = AndFilter::new(Vec::new());
        assert!(empty.is_empty());
        assert!(empty.accept(&file));
        let inverted = AndFilter::with_inverted(vec![matching()], true);
        assert!(inverted.is_inverted());
        assert!(inverted.accept(&file));
        assert!(!inverted.matches(&file));
    }

    #[test]
    fn or_filter__children_and_empty__match_any() {
        let file = dummy("http://example.com/file.txt");
        let matching = || -> Box<dyn FileFilter> { Box::new(PassThroughFilter::new(false)) };
        let rejecting = || -> Box<dyn FileFilter> {
            Box::new(AttributeFilter::new(FileAttribute::Directory, false))
        };
        let any = OrFilter::new(vec![rejecting(), matching()]);
        assert!(any.accept(&file));
        assert!(!any.is_inverted());
        assert_eq!(any.filters().len(), 2);
        assert!(!any.is_empty());
        let none = OrFilter::new(vec![rejecting(), rejecting()]);
        assert!(!none.accept(&file));
        let empty = OrFilter::new(Vec::new());
        assert!(empty.is_empty());
        assert!(empty.accept(&file));
        let inverted = OrFilter::with_inverted(vec![rejecting()], true);
        assert!(inverted.is_inverted());
        assert!(!inverted.accept(&file));
        assert!(inverted.matches(&file));
    }

    #[test]
    fn not_filter__inner__negates_matches() {
        let file = dummy("http://example.com/file.txt");
        let filter =
            NotFilter::new(Box::new(AttributeFilter::new(FileAttribute::Directory, false)));
        assert!(filter.accept(&file));
        assert!(!filter.is_inverted());
        assert!(!filter.inner().matches(&file));
        let negated = NotFilter::new(Box::new(PassThroughFilter::new(false)));
        assert!(!negated.accept(&file));
        let inner_inverted = NotFilter::new(Box::new(PassThroughFilter::new(true)));
        assert!(inner_inverted.accept(&file));
    }

    #[test]
    fn file_filter__batch_methods__follow_inversion() {
        let a = dummy("http://example.com/a.txt");
        let b = dummy("http://example.com/b.txt");
        let files = vec![a, b];
        let filter = StringFilter::ends_with(Criterion::Name, ".txt", true, false);
        assert!(filter.matches_all(&files));
        assert!(filter.accepts_all(&files));
        assert!(!filter.rejects_all(&files));
        assert_eq!(filter.filter_files(&files).len(), 2);

        let inverted = StringFilter::ends_with(Criterion::Name, ".txt", true, true);
        assert!(!inverted.matches_all(&files));
        assert!(inverted.accepts_all(&files));
        assert!(!inverted.rejects_all(&files));
        assert_eq!(inverted.filter_files(&files), Vec::<FileHandle>::new());

        let one = vec![dummy("http://example.com/a.txt"), dummy("http://example.com/b.bin")];
        assert!(!filter.matches_all(&one));
        assert!(!filter.accepts_all(&one));
        assert!(!filter.rejects_all(&one));
        assert_eq!(filter.filter_files(&one).len(), 1);
        assert_eq!(filter.filter_files(&[]), Vec::<FileHandle>::new());
        assert!(filter.matches_all(&[]));
        assert!(filter.accepts_all(&[]));
        assert!(filter.rejects_all(&[]));
    }

    #[test]
    fn ls__filter_and_none_and_error__list_children() {
        let dir = TempDir::new("filter-ls").expect("temp");
        fs::write(dir.path().join("a.txt"), b"a").expect("write");
        fs::write(dir.path().join("b.md"), b"b").expect("write");
        let handle = local(dir.path());
        let all = ls(&handle, None).expect("ls none");
        assert_eq!(all.len(), 2);
        let txt = StringFilter::extension(Criterion::Name, &[".txt"], false, false);
        let filtered = ls(&handle, Some(&txt)).expect("ls filter");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name(), "a.txt");
        let inverted = StringFilter::extension(Criterion::Name, &[".txt"], false, true);
        let rest = ls(&handle, Some(&inverted)).expect("ls inverted");
        assert_eq!(rest.len(), 1);
        assert_eq!(rest[0].name(), "b.md");
        let file = local(&dir.path().join("a.txt"));
        assert!(ls(&file, None).is_err());
    }
}
