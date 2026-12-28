//! Property-based проверки `mc-filter` (этап 4.7): каждый предикат и комбинатор
//! сверяется с наивной эталонной реализацией на случайных входах.
#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![allow(non_snake_case)]
// R4: тестовый крейт — expect() допустим.
#![allow(clippy::expect_used)]

use std::any::Any;
use std::io::{Read, Write};
use std::sync::Arc;

use mc_filter::{
    AndFilter, AttributeFilter, Comparison, Criterion, DateFilter, FileAttribute, FileFilter,
    NotFilter, OperationFilter, OrFilter, SizeFilter, StringFilter,
};
use mc_io::{RandomAccessRead, RandomAccessWrite};
use mc_vfs::{
    DummyFile, File, FileError, FileHandle, FileOperation, FilePermissions, FileUrl,
    PermissionAccess, PermissionBits, PermissionType, SchemeRegistry,
};
use proptest::prelude::*;

const OPERATIONS: [FileOperation; 14] = [
    FileOperation::ReadFile,
    FileOperation::RandomReadFile,
    FileOperation::WriteFile,
    FileOperation::AppendFile,
    FileOperation::RandomWriteFile,
    FileOperation::CreateDirectory,
    FileOperation::ListChildren,
    FileOperation::Delete,
    FileOperation::CopyRemotely,
    FileOperation::Rename,
    FileOperation::ChangeDate,
    FileOperation::ChangePermission,
    FileOperation::GetFreeSpace,
    FileOperation::GetTotalSpace,
];

/// Тестовый файл с управляемыми атрибутами, размером, датой и набором
/// поддерживаемых операций; остальные методы делегируются `DummyFile`.
#[derive(Debug)]
#[allow(clippy::struct_excessive_bools)] // тестовый мок: пять независимых булевых атрибутов файла
struct MockFile {
    inner: DummyFile,
    name: String,
    is_dir: bool,
    is_archive: bool,
    is_symlink: bool,
    is_system: bool,
    hidden: bool,
    size: i64,
    date: i64,
    operations: u16,
}

impl File for MockFile {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn url(&self) -> &FileUrl {
        self.inner.url()
    }

    fn resolve_url(&self, url: FileUrl) -> Result<FileHandle, FileError> {
        self.inner.resolve_url(url)
    }

    fn resolve_canonical(&self, canonical_location: &str) -> Result<FileHandle, FileError> {
        self.inner.resolve_canonical(canonical_location)
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn is_hidden(&self) -> bool {
        self.hidden
    }

    fn is_file_operation_supported(&self, operation: FileOperation) -> bool {
        OPERATIONS
            .iter()
            .position(|candidate| *candidate == operation)
            .is_some_and(|index| self.operations & (1 << index) != 0)
    }

    fn date(&self) -> i64 {
        self.date
    }

    fn change_date(&self, last_modified_ms: i64) -> Result<(), FileError> {
        self.inner.change_date(last_modified_ms)
    }

    fn size(&self) -> i64 {
        self.size
    }

    fn parent(&self) -> Option<FileHandle> {
        self.inner.parent()
    }

    fn set_parent(&self, parent: Option<FileHandle>) {
        self.inner.set_parent(parent);
    }

    fn exists(&self) -> bool {
        self.inner.exists()
    }

    fn owner(&self) -> Option<&str> {
        self.inner.owner()
    }

    fn can_get_owner(&self) -> bool {
        self.inner.can_get_owner()
    }

    fn group(&self) -> Option<&str> {
        self.inner.group()
    }

    fn can_get_group(&self) -> bool {
        self.inner.can_get_group()
    }

    fn permissions(&self) -> &dyn FilePermissions {
        self.inner.permissions()
    }

    fn changeable_permissions(&self) -> &dyn PermissionBits {
        self.inner.changeable_permissions()
    }

    fn change_permission(
        &self,
        access: PermissionAccess,
        permission: PermissionType,
        enabled: bool,
    ) -> Result<(), FileError> {
        self.inner.change_permission(access, permission, enabled)
    }

    fn is_directory(&self) -> bool {
        self.is_dir
    }

    fn is_archive(&self) -> bool {
        self.is_archive
    }

    fn is_symlink(&self) -> bool {
        self.is_symlink
    }

    fn is_system(&self) -> bool {
        self.is_system
    }

    fn children(&self) -> Result<Vec<FileHandle>, FileError> {
        self.inner.children()
    }

    fn mkdir(&self) -> Result<(), FileError> {
        self.inner.mkdir()
    }

    fn input_stream(&self) -> Result<Box<dyn Read + Send>, FileError> {
        self.inner.input_stream()
    }

    fn output_stream(&self) -> Result<Box<dyn Write + Send>, FileError> {
        self.inner.output_stream()
    }

    fn append_output_stream(&self) -> Result<Box<dyn Write + Send>, FileError> {
        self.inner.append_output_stream()
    }

    fn random_access_input_stream(&self) -> Result<Box<dyn RandomAccessRead + Send>, FileError> {
        self.inner.random_access_input_stream()
    }

    fn random_access_output_stream(&self) -> Result<Box<dyn RandomAccessWrite + Send>, FileError> {
        self.inner.random_access_output_stream()
    }

    fn delete(&self) -> Result<(), FileError> {
        self.inner.delete()
    }

    fn rename_to(&self, dest: &FileHandle) -> Result<(), FileError> {
        self.inner.rename_to(dest)
    }

    fn copy_remotely_to(&self, dest: &FileHandle) -> Result<(), FileError> {
        self.inner.copy_remotely_to(dest)
    }

    fn free_space(&self) -> Result<i64, FileError> {
        self.inner.free_space()
    }

    fn total_space(&self) -> Result<i64, FileError> {
        self.inner.total_space()
    }
}

/// Фиксированный фильтр с заданными `accept`/`inverted` для проверки
/// комбинаторов.
#[derive(Debug)]
struct FixedFilter {
    accept: bool,
    inverted: bool,
}

impl FileFilter for FixedFilter {
    fn accept(&self, _file: &FileHandle) -> bool {
        self.accept
    }

    fn is_inverted(&self) -> bool {
        self.inverted
    }
}

fn registry() -> SchemeRegistry {
    SchemeRegistry::with_builtin_handlers("/home/fixture")
}

fn mock_handle(name: &str, attrs: [bool; 5], size: i64, date: i64, operations: u16) -> FileHandle {
    let url = FileUrl::parse("unknown://host/mock", &registry()).expect("parse url");
    FileHandle::new(Arc::new(MockFile {
        inner: DummyFile::new(url),
        name: name.to_owned(),
        is_dir: attrs[0],
        is_archive: attrs[1],
        is_symlink: attrs[2],
        is_system: attrs[3],
        hidden: attrs[4],
        size,
        date,
        operations,
    }))
}

fn dummy(location: &str) -> FileHandle {
    let url = FileUrl::parse(location, &registry()).expect("parse url");
    FileHandle::new(Arc::new(DummyFile::new(url)))
}

fn text() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            Just('a'),
            Just('A'),
            Just('b'),
            Just('B'),
            Just('.'),
            Just('x'),
            Just('X'),
            Just('з'),
            Just('З'),
            Just('т'),
            Just('0'),
            Just(' '),
        ],
        0..16,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

fn lower(value: &str) -> String {
    value.chars().flat_map(char::to_lowercase).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StringOp {
    Equals,
    StartsWith,
    EndsWith,
    Contains,
    Extension,
}

fn string_op() -> impl Strategy<Value = StringOp> {
    prop_oneof![
        Just(StringOp::Equals),
        Just(StringOp::StartsWith),
        Just(StringOp::EndsWith),
        Just(StringOp::Contains),
        Just(StringOp::Extension),
    ]
}

fn regex_pattern() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just(".*"), Just("[a-z]+"), Just("a|ab"), Just("[0-9]+\\.[a-z]+"), Just(""),]
}

fn naive_regex(pattern: &str, value: &str, case_sensitive: bool) -> bool {
    let normalized = if case_sensitive { value.to_owned() } else { value.to_ascii_lowercase() };
    match pattern {
        ".*" => true,
        "[a-z]+" => !normalized.is_empty() && normalized.chars().all(|ch| ch.is_ascii_lowercase()),
        "a|ab" => normalized == "a" || normalized == "ab",
        "[0-9]+\\.[a-z]+" => {
            let Some((digits, letters)) = normalized.split_once('.') else {
                return false;
            };
            !digits.is_empty()
                && digits.chars().all(|ch| ch.is_ascii_digit())
                && !letters.is_empty()
                && letters.chars().all(|ch| ch.is_ascii_lowercase())
        }
        "" => value.is_empty(),
        other => panic!("unexpected pattern: {other}"),
    }
}

fn attributes_strategy() -> impl Strategy<Value = FileAttribute> {
    prop_oneof![
        Just(FileAttribute::Directory),
        Just(FileAttribute::File),
        Just(FileAttribute::Browsable),
        Just(FileAttribute::Archive),
        Just(FileAttribute::Symlink),
        Just(FileAttribute::Hidden),
        Just(FileAttribute::Root),
        Just(FileAttribute::System),
    ]
}

fn comparison_strategy() -> impl Strategy<Value = Comparison> {
    prop_oneof![
        Just(Comparison::Less),
        Just(Comparison::LessOrEqual),
        Just(Comparison::Equal),
        Just(Comparison::NotEqual),
        Just(Comparison::GreaterOrEqual),
        Just(Comparison::Greater),
    ]
}

proptest! {
    #[test]
    fn string_filter__naive_reference__agrees(
        value in text(),
        pattern in text(),
        extensions in prop::collection::vec(text(), 0..3),
        op in string_op(),
        case_sensitive in any::<bool>(),
        inverted in any::<bool>(),
    ) {
        let filter = match op {
            StringOp::Equals => StringFilter::equals(Criterion::Name, &pattern, case_sensitive, inverted),
            StringOp::StartsWith => StringFilter::starts_with(Criterion::Name, &pattern, case_sensitive, inverted),
            StringOp::EndsWith => StringFilter::ends_with(Criterion::Name, &pattern, case_sensitive, inverted),
            StringOp::Contains => StringFilter::contains(Criterion::Name, &pattern, case_sensitive, inverted),
            StringOp::Extension => {
                let refs: Vec<&str> = extensions.iter().map(String::as_str).collect();
                StringFilter::extension(Criterion::Name, &refs, case_sensitive, inverted)
            }
        };
        let expected = match op {
            StringOp::Equals => {
                if case_sensitive { value == pattern } else { lower(&value) == lower(&pattern) }
            }
            StringOp::StartsWith => {
                if case_sensitive {
                    value.starts_with(&pattern)
                } else {
                    lower(&value).starts_with(&lower(&pattern))
                }
            }
            StringOp::EndsWith => {
                if case_sensitive {
                    value.ends_with(&pattern)
                } else {
                    lower(&value).ends_with(&lower(&pattern))
                }
            }
            StringOp::Contains => {
                if case_sensitive {
                    value.contains(&pattern)
                } else {
                    lower(&value).contains(&lower(&pattern))
                }
            }
            StringOp::Extension => extensions.iter().any(|extension| {
                if case_sensitive {
                    value.ends_with(extension)
                } else {
                    lower(&value).ends_with(&lower(extension))
                }
            }),
        };
        prop_assert_eq!(filter.accept_value(&value), expected);
        prop_assert_eq!(filter.matches_value(&value), if inverted { !expected } else { expected });
        prop_assert_eq!(filter.reject_value(&value), !expected);
    }

    #[test]
    fn regex_filter__full_match__agrees_with_naive(
        value in text(),
        pattern in regex_pattern(),
        case_sensitive in any::<bool>(),
        inverted in any::<bool>(),
    ) {
        let filter = StringFilter::regex(Criterion::Name, pattern, case_sensitive, inverted)
            .expect("valid regex");
        let expected = naive_regex(pattern, &value, case_sensitive);
        prop_assert_eq!(filter.accept_value(&value), expected);
        prop_assert_eq!(filter.matches_value(&value), if inverted { !expected } else { expected });
    }

    #[test]
    fn string_filter__file_target__agrees_with_criterion_value(
        pattern in text(),
        op in string_op(),
        target in prop_oneof![Just(Criterion::Name), Just(Criterion::Path)],
        case_sensitive in any::<bool>(),
        inverted in any::<bool>(),
    ) {
        let file = dummy("http://example.com/dir/notes.txt");
        let filter = match op {
            StringOp::Equals => StringFilter::equals(target, &pattern, case_sensitive, inverted),
            StringOp::StartsWith => StringFilter::starts_with(target, &pattern, case_sensitive, inverted),
            StringOp::EndsWith => StringFilter::ends_with(target, &pattern, case_sensitive, inverted),
            StringOp::Contains => StringFilter::contains(target, &pattern, case_sensitive, inverted),
            StringOp::Extension => StringFilter::extension(target, &[&pattern], case_sensitive, inverted),
        };
        let criterion_value = match target {
            Criterion::Name => file.name().to_owned(),
            Criterion::Path => file.path(),
        };
        prop_assert_eq!(filter.accept(&file), filter.accept_value(&criterion_value));
        prop_assert_eq!(filter.matches(&file), filter.matches_value(&criterion_value));
    }

    #[test]
    fn attribute_filter__mock_file__agrees_with_fields(
        attrs in any::<[bool; 5]>(),
        attribute in attributes_strategy(),
        inverted in any::<bool>(),
    ) {
        let file = mock_handle("mock", attrs, 0, 0, 0);
        let filter = AttributeFilter::new(attribute, inverted);
        let expected = match attribute {
            FileAttribute::Directory => attrs[0],
            FileAttribute::File => !attrs[0],
            FileAttribute::Browsable => attrs[0] || attrs[1],
            FileAttribute::Archive => attrs[1],
            FileAttribute::Symlink => attrs[2],
            FileAttribute::Hidden => attrs[4],
            FileAttribute::Root => false,
            FileAttribute::System => attrs[3],
        };
        prop_assert_eq!(filter.accept(&file), expected);
        prop_assert_eq!(filter.matches(&file), if inverted { !expected } else { expected });
    }

    #[test]
    fn operation_filter__mock_file__agrees_with_operations_mask(
        operation_index in 0usize..OPERATIONS.len(),
        operations in any::<u16>(),
        inverted in any::<bool>(),
    ) {
        let file = mock_handle("mock", [false; 5], 0, 0, operations);
        let filter = OperationFilter::new(OPERATIONS[operation_index], inverted);
        let expected = operations & (1 << operation_index) != 0;
        prop_assert_eq!(filter.accept(&file), expected);
        prop_assert_eq!(filter.matches(&file), if inverted { !expected } else { expected });
    }

    #[test]
    fn size_filter__mock_file__agrees_with_comparison(
        size in -1000i64..1000,
        threshold in -1000i64..1000,
        comparison in comparison_strategy(),
        inverted in any::<bool>(),
    ) {
        let file = mock_handle("mock", [false; 5], size, 0, 0);
        let filter = SizeFilter::new(comparison, threshold, inverted);
        let expected = match comparison {
            Comparison::Less => size < threshold,
            Comparison::LessOrEqual => size <= threshold,
            Comparison::Equal => size == threshold,
            Comparison::NotEqual => size != threshold,
            Comparison::GreaterOrEqual => size >= threshold,
            Comparison::Greater => size > threshold,
        };
        prop_assert_eq!(filter.accept(&file), expected);
        prop_assert_eq!(filter.matches(&file), if inverted { !expected } else { expected });
    }

    #[test]
    fn date_filter__mock_file__agrees_with_comparison(
        date in -1000i64..1000,
        threshold in -1000i64..1000,
        comparison in comparison_strategy(),
        inverted in any::<bool>(),
    ) {
        let file = mock_handle("mock", [false; 5], 0, date, 0);
        let filter = DateFilter::new(comparison, threshold, inverted);
        let expected = match comparison {
            Comparison::Less => date < threshold,
            Comparison::LessOrEqual => date <= threshold,
            Comparison::Equal => date == threshold,
            Comparison::NotEqual => date != threshold,
            Comparison::GreaterOrEqual => date >= threshold,
            Comparison::Greater => date > threshold,
        };
        prop_assert_eq!(filter.accept(&file), expected);
        prop_assert_eq!(filter.matches(&file), if inverted { !expected } else { expected });
    }

    #[test]
    fn combinators__fixed_children__agree_with_boolean_logic(
        flags in prop::collection::vec((any::<bool>(), any::<bool>()), 0..5),
        and_inverted in any::<bool>(),
        or_inverted in any::<bool>(),
        not_child in (any::<bool>(), any::<bool>()),
    ) {
        let file = mock_handle("mock", [false; 5], 0, 0, 0);
        let child_matches: Vec<bool> =
            flags.iter().map(|&(accept, inverted)| if inverted { !accept } else { accept }).collect();
        let expected_and = child_matches.iter().all(|matched| *matched);
        let expected_or = child_matches.is_empty() || child_matches.iter().any(|matched| *matched);
        let make_children = || -> Vec<Box<dyn FileFilter>> {
            flags
                .iter()
                .map(|&(accept, inverted)| {
                    Box::new(FixedFilter { accept, inverted }) as Box<dyn FileFilter>
                })
                .collect()
        };
        let and = AndFilter::with_inverted(make_children(), and_inverted);
        let or = OrFilter::with_inverted(make_children(), or_inverted);
        prop_assert_eq!(and.accept(&file), expected_and);
        prop_assert_eq!(and.matches(&file), if and_inverted { !expected_and } else { expected_and });
        prop_assert_eq!(or.accept(&file), expected_or);
        prop_assert_eq!(or.matches(&file), if or_inverted { !expected_or } else { expected_or });

        let (child_accept, child_inverted) = not_child;
        let inner_matches = if child_inverted { !child_accept } else { child_accept };
        let not = NotFilter::new(Box::new(FixedFilter { accept: child_accept, inverted: child_inverted }));
        prop_assert_eq!(not.accept(&file), !inner_matches);
        prop_assert_eq!(not.matches(&file), !inner_matches);
    }
}
