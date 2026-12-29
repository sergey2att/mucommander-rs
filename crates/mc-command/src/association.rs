//! Ассоциации команд с файлами (`CommandAssociation`,
//! `PermissionsFileFilter`, `AssociationWriter` Java-оригинала).
//!
//! Ассоциация сопоставляет команде фильтр файлов: маску имени (регулярное
//! выражение, бывший `RegexpFilenameFilter`), скрытость/симлинк (бывший
//! `AttributeFileFilter`), права пользователя (бывший
//! `PermissionsFileFilter`: `READ`/`WRITE`/`EXECUTE`), либо их конъюнкцию
//! (`AndFileFilter`).
//!
//! Отличия от Java-оригинала:
//!
//! - вместо произвольного `FileFilter` с `instanceof`-сериализацией —
//!   перечисление [`AssociationFilter`], которое само знает, как описать себя
//!   в `associations.xml`; это исключает молчаливую потерю неизвестных
//!   фильтров при записи;
//! - квирк Java сохранён: в `associations.xml` атрибут `hidden`/`symlink`
//!   инвертирован относительно фильтра (`setIsHidden(!isInverted())` при
//!   записи и `new AttributeFileFilter(..., isHidden)` при чтении), поэтому
//!   значение `true` означает «отклонять скрытые/ссылки»; поведение сверено
//!   golden-фикстурой и зафиксировано в бэклоге;
//! - `AssociationFactory` слит с `CommandRegistry` (см. `registry`).

use std::io::Write;

use mc_filter::{Criterion, FileFilter, StringFilter};
use mc_util::xml::{XmlAttributes, XmlWriter};
use mc_vfs::{FileHandle, PermissionAccess, PermissionType};

use crate::builder::AssociationBuilder;
use crate::command::Command;
use crate::error::CommandError;

const ELEMENT_ROOT: &str = "associations";
const ELEMENT_ASSOCIATION: &str = "association";
const ELEMENT_MASK: &str = "filename";
const ELEMENT_SYMLINK: &str = "symlink";
const ELEMENT_HIDDEN: &str = "hidden";
const ELEMENT_READABLE: &str = "readable";
const ELEMENT_WRITABLE: &str = "writable";
const ELEMENT_EXECUTABLE: &str = "executable";
const ATTRIBUTE_COMMAND: &str = "command";
const ATTRIBUTE_VALUE: &str = "value";
const ATTRIBUTE_CASE_SENSITIVE: &str = "case_sensitive";
const VALUE_TRUE: &str = "true";
const VALUE_FALSE: &str = "false";

/// Фильтр ассоциации (порт `RegexpFilenameFilter`, `AttributeFileFilter`,
/// `PermissionsFileFilter` и `AndFileFilter` из `mucommander-command`).
#[derive(Debug)]
pub enum AssociationFilter {
    /// Маска имени файла (`RegexpFilenameFilter`): полное совпадение.
    Mask {
        /// Исходное регулярное выражение (`getRegularExpression`).
        pattern: String,
        /// Учитывается ли регистр (`isCaseSensitive`).
        case_sensitive: bool,
        /// Скомпилированный фильтр `mc-filter`.
        compiled: StringFilter,
    },
    /// Фильтр скрытых файлов (`AttributeFileFilter(HIDDEN, inverted)`).
    Hidden {
        /// Инверсия, как в Java `AttributeFileFilter(attribute, inverted)`.
        inverted: bool,
    },
    /// Фильтр символических ссылок (`AttributeFileFilter(SYMLINK, inverted)`).
    Symlink {
        /// Инверсия, как в Java `AttributeFileFilter(attribute, inverted)`.
        inverted: bool,
    },
    /// Фильтр права пользователя (`PermissionsFileFilter`).
    Permission {
        /// Проверяемое право (`PermissionType`).
        permission: PermissionType,
        /// `true` — право должно быть установлено, `false` — снято.
        required: bool,
    },
    /// Конъюнкция фильтров (`AndFileFilter`); пустая принимает всё.
    And(Vec<Self>),
}

impl AssociationFilter {
    /// Создаёт фильтр-маску имени (`RegexpFilenameFilter`).
    ///
    /// # Errors
    ///
    /// [`CommandError::InvalidFilter`] при невалидном регулярном выражении.
    pub fn mask(pattern: &str, case_sensitive: bool) -> Result<Self, CommandError> {
        let compiled = StringFilter::regex(Criterion::Name, pattern, case_sensitive, false)?;
        Ok(Self::Mask { pattern: pattern.to_owned(), case_sensitive, compiled })
    }

    /// Создаёт фильтр скрытых файлов с заданной инверсией
    /// (`AttributeFileFilter(HIDDEN, inverted)`).
    #[must_use]
    pub const fn hidden(inverted: bool) -> Self {
        Self::Hidden { inverted }
    }

    /// Создаёт фильтр символических ссылок
    /// (`AttributeFileFilter(SYMLINK, inverted)`).
    #[must_use]
    pub const fn symlink(inverted: bool) -> Self {
        Self::Symlink { inverted }
    }

    /// Создаёт фильтр права пользователя (`PermissionsFileFilter`).
    #[must_use]
    pub const fn permission(permission: PermissionType, required: bool) -> Self {
        Self::Permission { permission, required }
    }

    /// Создаёт конъюнкцию фильтров (`AndFileFilter`).
    #[must_use]
    pub const fn all(filters: Vec<Self>) -> Self {
        Self::And(filters)
    }
}

impl FileFilter for AssociationFilter {
    fn accept(&self, file: &FileHandle) -> bool {
        match self {
            Self::Mask { compiled, .. } => compiled.accept(file),
            Self::Hidden { inverted } => file.is_hidden() != *inverted,
            Self::Symlink { inverted } => file.is_symlink() != *inverted,
            Self::Permission { permission, required } => {
                file.permissions().bit_value(PermissionAccess::User, *permission) == *required
            }
            Self::And(filters) => filters.iter().all(|filter| filter.matches(file)),
        }
    }

    fn is_inverted(&self) -> bool {
        false
    }
}

/// Команда, ассоциированная с фильтром файлов (`CommandAssociation`).
#[derive(Debug)]
pub struct CommandAssociation {
    command: Command,
    filter: AssociationFilter,
}

impl CommandAssociation {
    /// Создаёт ассоциацию команды с фильтром.
    #[must_use]
    pub const fn new(command: Command, filter: AssociationFilter) -> Self {
        Self { command, filter }
    }

    /// Подходит ли файл под ассоциацию (`accept`: `fileFilter.match(file)`).
    #[must_use]
    pub fn accept(&self, file: &FileHandle) -> bool {
        self.filter.matches(file)
    }

    /// Команда ассоциации (`getCommand`).
    #[must_use]
    pub const fn command(&self) -> &Command {
        &self.command
    }

    /// Фильтр ассоциации (`getFilter`).
    #[must_use]
    pub const fn filter(&self) -> &AssociationFilter {
        &self.filter
    }
}

/// Писатель `associations.xml` (`AssociationWriter`).
///
/// Вывод побайтово повторяет Java-оригинал (`XmlWriter` из `commons-util`):
/// XML-декларация UTF-8, отступ 4 пробела, самозакрывающиеся элементы.
pub struct AssociationWriter<W: Write> {
    out: XmlWriter<W>,
}

impl<W: Write> AssociationWriter<W> {
    /// Создаёт писатель и печатает XML-декларацию.
    ///
    /// # Errors
    ///
    /// Ошибка записи заголовка в `out`.
    pub fn new(out: W) -> Result<Self, CommandError> {
        Ok(Self { out: XmlWriter::new(out)? })
    }

    /// Возвращает исходный писатель (`XmlWriter.into_inner`).
    #[must_use]
    pub fn into_inner(self) -> W {
        self.out.into_inner()
    }

    fn write_bool_element(&mut self, element: &str, value: bool) -> Result<(), CommandError> {
        let mut attributes = XmlAttributes::new();
        attributes.add(ATTRIBUTE_VALUE, bool_value(value));
        self.out.write_standalone_element_with_attributes(element, &attributes)?;
        Ok(())
    }
}

const fn bool_value(value: bool) -> &'static str {
    if value { VALUE_TRUE } else { VALUE_FALSE }
}

impl<W: Write> AssociationBuilder for AssociationWriter<W> {
    fn start_building(&mut self) -> Result<(), CommandError> {
        self.out.start_element(ELEMENT_ROOT)?;
        self.out.println()?;
        Ok(())
    }

    fn end_building(&mut self) -> Result<(), CommandError> {
        self.out.end_element(ELEMENT_ROOT)?;
        Ok(())
    }

    fn start_association(&mut self, command: &str) -> Result<(), CommandError> {
        let mut attributes = XmlAttributes::new();
        attributes.add(ATTRIBUTE_COMMAND, command);
        self.out.start_element_with_attributes(ELEMENT_ASSOCIATION, &attributes)?;
        self.out.println()?;
        Ok(())
    }

    fn end_association(&mut self) -> Result<(), CommandError> {
        self.out.end_element(ELEMENT_ASSOCIATION)?;
        Ok(())
    }

    fn set_mask(&mut self, mask: &str, case_sensitive: bool) -> Result<(), CommandError> {
        let mut attributes = XmlAttributes::new();
        attributes.add(ATTRIBUTE_VALUE, mask);
        if !case_sensitive {
            attributes.add(ATTRIBUTE_CASE_SENSITIVE, VALUE_FALSE);
        }
        self.out.write_standalone_element_with_attributes(ELEMENT_MASK, &attributes)?;
        Ok(())
    }

    fn set_is_symlink(&mut self, is_symlink: bool) -> Result<(), CommandError> {
        self.write_bool_element(ELEMENT_SYMLINK, is_symlink)
    }

    fn set_is_hidden(&mut self, is_hidden: bool) -> Result<(), CommandError> {
        self.write_bool_element(ELEMENT_HIDDEN, is_hidden)
    }

    fn set_is_readable(&mut self, is_readable: bool) -> Result<(), CommandError> {
        self.write_bool_element(ELEMENT_READABLE, is_readable)
    }

    fn set_is_writable(&mut self, is_writable: bool) -> Result<(), CommandError> {
        self.write_bool_element(ELEMENT_WRITABLE, is_writable)
    }

    fn set_is_executable(&mut self, is_executable: bool) -> Result<(), CommandError> {
        self.write_bool_element(ELEMENT_EXECUTABLE, is_executable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_vfs::{DummyFile, FileUrl, SchemeRegistry};
    use std::io;
    use std::sync::Arc;

    fn dummy(location: &str) -> FileHandle {
        let registry = SchemeRegistry::with_builtin_handlers("");
        let url = FileUrl::parse(location, &registry).expect("url");
        FileHandle::new(Arc::new(DummyFile::new(url)))
    }

    fn local(path: &std::path::Path) -> FileHandle {
        let location = path.to_str().expect("utf8 path");
        FileHandle::new(Arc::new(
            mc_vfs_local::LocalFile::from_absolute_location(location).expect("local file"),
        ))
    }

    struct FailingWriter {
        remaining: usize,
    }

    impl Write for FailingWriter {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            if self.remaining == 0 {
                return Err(io::Error::other("boom"));
            }
            let take = data.len().min(self.remaining);
            self.remaining -= take;
            Ok(take)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn write_associations(
        build: impl FnOnce(&mut AssociationWriter<Vec<u8>>) -> Result<(), CommandError>,
    ) -> String {
        let mut writer = AssociationWriter::new(Vec::new()).expect("writer");
        build(&mut writer).expect("build");
        let bytes = writer.into_inner();
        String::from_utf8(bytes).expect("utf8")
    }

    #[test]
    fn mask__regex__matches_full_name_case_sensitivity() {
        let file = dummy("unknown://host/dir/Report.TXT");
        let sensitive = AssociationFilter::mask("Report\\.TXT", true).expect("mask");
        let insensitive = AssociationFilter::mask("report\\.txt", false).expect("mask");
        let wrong = AssociationFilter::mask("Report", true).expect("mask");
        assert!(sensitive.accept(&file));
        assert!(insensitive.accept(&file));
        assert!(!wrong.accept(&file));
        assert!(!sensitive.is_inverted());
        assert!(matches!(
            AssociationFilter::mask("(Report\\.TXT", true),
            Err(CommandError::InvalidFilter(_))
        ));
    }

    #[test]
    fn mask__fields__preserve_pattern_and_case_sensitivity() {
        let filter = AssociationFilter::mask("abc", false).expect("mask");
        match filter {
            AssociationFilter::Mask { pattern, case_sensitive, .. } => {
                assert_eq!(pattern, "abc");
                assert!(!case_sensitive);
            }
            other => panic!("unexpected filter {other:?}"),
        }
    }

    #[test]
    fn hidden_and_symlink__inversion__matches_java_attribute_filter() {
        let hidden = dummy("unknown://host/dir/.secret");
        let visible = dummy("unknown://host/dir/file.txt");
        assert!(AssociationFilter::hidden(false).accept(&hidden));
        assert!(!AssociationFilter::hidden(false).accept(&visible));
        assert!(!AssociationFilter::hidden(true).accept(&hidden));
        assert!(AssociationFilter::hidden(true).accept(&visible));
        assert!(!AssociationFilter::hidden(true).is_inverted());
        // DummyFile не является ссылкой: неинвертированный фильтр отклоняет,
        // инвертированный — принимает.
        assert!(!AssociationFilter::symlink(false).accept(&visible));
        assert!(AssociationFilter::symlink(true).accept(&visible));
    }

    #[cfg(unix)]
    #[test]
    fn symlink__local_link__accepted_by_non_inverted_filter() {
        use mc_testkit::TempDir;
        use std::os::unix::fs::symlink;

        let dir = TempDir::new("mc-command-symlink").expect("temp dir");
        let target = dir.path().join("target.txt");
        let link = dir.path().join("link.txt");
        std::fs::write(&target, b"x").expect("write");
        symlink(&target, &link).expect("symlink");
        let handle = local(&link);
        assert!(AssociationFilter::symlink(false).accept(&handle));
        assert!(!AssociationFilter::symlink(true).accept(&handle));
    }

    #[cfg(unix)]
    #[test]
    fn permission__local_file_bits__checks_required_state() {
        use mc_testkit::TempDir;
        use std::os::unix::fs::PermissionsExt;

        let dir = TempDir::new("mc-command-perm").expect("temp dir");
        let path = dir.path().join("file.txt");
        std::fs::write(&path, b"x").expect("write");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).expect("chmod");
        let handle = local(&path);
        assert!(AssociationFilter::permission(PermissionType::Read, true).accept(&handle));
        assert!(!AssociationFilter::permission(PermissionType::Read, false).accept(&handle));
        assert!(AssociationFilter::permission(PermissionType::Write, true).accept(&handle));
        assert!(!AssociationFilter::permission(PermissionType::Execute, true).accept(&handle));
        assert!(AssociationFilter::permission(PermissionType::Execute, false).accept(&handle));
    }

    #[test]
    fn permission__dummy_file_no_bits__checks_negated_state() {
        let file = dummy("unknown://host/file");
        assert!(!AssociationFilter::permission(PermissionType::Read, true).accept(&file));
        assert!(AssociationFilter::permission(PermissionType::Read, false).accept(&file));
    }

    #[test]
    fn and__empty_and_multiple__conjunction_semantics() {
        let txt = dummy("unknown://host/file.txt");
        let bin = dummy("unknown://host/file.bin");
        assert!(AssociationFilter::all(Vec::new()).accept(&txt));
        let both = AssociationFilter::all(vec![
            AssociationFilter::mask(".*\\.txt", true).expect("mask"),
            AssociationFilter::hidden(true),
        ]);
        assert!(both.accept(&txt));
        assert!(!both.accept(&bin));
    }

    #[test]
    fn command_association__getters_and_accept__delegate_to_filter() {
        let command = Command::new("open", "open $f");
        let association = CommandAssociation::new(
            command.clone(),
            AssociationFilter::mask(".*\\.txt", true).expect("mask"),
        );
        assert_eq!(association.command(), &command);
        assert!(matches!(association.filter(), AssociationFilter::Mask { .. }));
        assert!(association.accept(&dummy("unknown://host/a.txt")));
        assert!(!association.accept(&dummy("unknown://host/a.md")));
    }

    #[test]
    fn writer__full_association__matches_java_xml() {
        let xml = write_associations(|writer| {
            writer.start_building()?;
            writer.start_association("view")?;
            writer.set_mask(".*\\.txt", false)?;
            writer.set_mask("^a", true)?;
            writer.set_is_hidden(true)?;
            writer.set_is_symlink(false)?;
            writer.set_is_readable(true)?;
            writer.set_is_writable(false)?;
            writer.set_is_executable(true)?;
            writer.end_association()?;
            writer.end_building()
        });
        assert_eq!(
            xml,
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <associations>\n\
             \x20   <association command=\"view\">\n\
             \x20       <filename value=\".*\\.txt\" case_sensitive=\"false\"/>\n\
             \x20       <filename value=\"^a\"/>\n\
             \x20       <hidden value=\"true\"/>\n\
             \x20       <symlink value=\"false\"/>\n\
             \x20       <readable value=\"true\"/>\n\
             \x20       <writable value=\"false\"/>\n\
             \x20       <executable value=\"true\"/>\n\
             \x20   </association>\n\
             </associations>\n"
        );
    }

    #[test]
    fn writer__empty_list__matches_java_root_only() {
        let xml = write_associations(|writer| {
            writer.start_building()?;
            writer.end_building()
        });
        assert_eq!(
            xml,
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<associations>\n</associations>\n"
        );
    }

    #[test]
    fn writer__failing_output__returns_io_error() {
        let mut failing = FailingWriter { remaining: 0 };
        assert!(failing.flush().is_ok());
        assert!(AssociationWriter::new(FailingWriter { remaining: 0 }).is_err());

        let header_len = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n".len();
        let mut writer =
            AssociationWriter::new(FailingWriter { remaining: header_len }).expect("header fits");
        let error = writer.start_building().expect_err("write fails");
        assert!(matches!(error, CommandError::Io(_)));

        let mut writer =
            AssociationWriter::new(FailingWriter { remaining: usize::MAX }).expect("writer");
        assert!(writer.start_building().is_ok());
        assert!(writer.start_association("a").is_ok());
        assert!(writer.set_mask("x", false).is_ok());
        assert!(writer.set_is_hidden(true).is_ok());
        assert!(writer.set_is_symlink(true).is_ok());
        assert!(writer.set_is_readable(true).is_ok());
        assert!(writer.set_is_writable(true).is_ok());
        assert!(writer.set_is_executable(true).is_ok());
        assert!(writer.end_association().is_ok());
        assert!(writer.end_building().is_ok());
    }
}
