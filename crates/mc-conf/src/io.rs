//! I/O конфигурации: ошибки, builder, ридеры, источники и методы
//! [`Configuration`] для чтения/записи.
//!
//! Порт `ConfigurationReader`, `ConfigurationBuilder`, `ConfigurationSource`,
//! `FileConfigurationSource` и исключений `commons-conf`. В отличие от Java
//! фабрик ридеров/писателей нет: нужный формат передаётся явно
//! (`read_with` / `write_with`), а по умолчанию используется XML.

use std::fmt;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::MutexGuard;

use crate::config::Configuration;
use crate::event::ConfigurationEvent;
use crate::section::ConfigurationSection;
use crate::xml::{XmlConfigurationReader, XmlConfigurationWriter};

/// Имя корневого элемента XML по умолчанию (`XmlConfigurationWriter.FACTORY`).
pub const DEFAULT_ROOT_ELEMENT: &str = "prefs";

/// Ошибка чтения/записи конфигурации.
///
/// Соответствует иерархии `ConfigurationException` из `commons-conf`:
/// [`ConfIoError::Format`] — `ConfigurationFormatException` с позицией в
/// источнике, [`ConfIoError::Structure`] — `ConfigurationStructureException`,
/// [`ConfIoError::Writer`] — ошибка сериализации, [`ConfIoError::Io`] —
/// ошибка потока.
#[derive(Debug)]
#[non_exhaustive]
pub enum ConfIoError {
    /// Ошибка ввода-вывода.
    Io(io::Error),
    /// Синтаксическая ошибка входного потока.
    Format {
        /// Текст ошибки.
        message: String,
        /// Номер строки (с 1), если известен.
        line: Option<usize>,
        /// Номер колонки (с 1), если известен.
        column: Option<usize>,
    },
    /// Несогласованная структура конфигурации.
    Structure(String),
    /// Ошибка сериализации (например, недопустимый для XML символ).
    Writer(String),
}

impl fmt::Display for ConfIoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "I/O error: {error}"),
            Self::Format { message, line, column } => {
                write!(f, "{message}")?;
                match (line, column) {
                    (Some(line), Some(column)) => write!(f, " at line {line}, column {column}"),
                    (Some(line), None) => write!(f, " at line {line}"),
                    (None, Some(column)) => write!(f, " at column {column}"),
                    (None, None) => Ok(()),
                }
            }
            Self::Structure(message) | Self::Writer(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for ConfIoError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Format { .. } | Self::Structure(_) | Self::Writer(_) => None,
        }
    }
}

impl From<io::Error> for ConfIoError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl ConfIoError {
    /// Создаёт ошибку формата с позицией в источнике.
    pub(crate) fn format(
        message: impl Into<String>,
        line: Option<usize>,
        column: Option<usize>,
    ) -> Self {
        Self::Format { message: message.into(), line, column }
    }
}

/// Приёмник событий структуры конфигурации (порт `ConfigurationBuilder`).
///
/// Методы по умолчанию ничего не делают — это замена
/// `DefaultConfigurationBuilder`.
pub trait ConfigurationBuilder {
    /// Начало конфигурации.
    ///
    /// # Errors
    ///
    /// Любая ошибка конфигурации.
    fn start_configuration(&mut self) -> Result<(), ConfIoError> {
        Ok(())
    }

    /// Конец конфигурации.
    ///
    /// # Errors
    ///
    /// Любая ошибка конфигурации.
    fn end_configuration(&mut self) -> Result<(), ConfIoError> {
        Ok(())
    }

    /// Начало секции `name`.
    ///
    /// # Errors
    ///
    /// Любая ошибка конфигурации.
    fn start_section(&mut self, name: &str) -> Result<(), ConfIoError> {
        let _ = name;
        Ok(())
    }

    /// Конец секции `name`.
    ///
    /// # Errors
    ///
    /// Любая ошибка конфигурации.
    fn end_section(&mut self, name: &str) -> Result<(), ConfIoError> {
        let _ = name;
        Ok(())
    }

    /// Переменная `name` со значением `value` в текущей секции.
    ///
    /// # Errors
    ///
    /// Любая ошибка конфигурации.
    fn add_variable(&mut self, name: &str, value: &str) -> Result<(), ConfIoError> {
        let _ = (name, value);
        Ok(())
    }
}

/// Пустой builder — порт `DefaultConfigurationBuilder`.
#[derive(Debug, Clone, Copy, Default)]
pub struct DefaultConfigurationBuilder;

impl ConfigurationBuilder for DefaultConfigurationBuilder {}

/// Чтение конфигурации из потока (порт `ConfigurationReader`).
pub trait ConfigurationReader {
    /// Читает данные из `input` и передаёт события в `builder`.
    ///
    /// # Errors
    ///
    /// [`ConfIoError::Io`] при ошибке потока, [`ConfIoError::Format`] при
    /// синтаксической ошибке, а также ошибки, возвращённые `builder`.
    fn read(
        &mut self,
        input: &mut dyn Read,
        builder: &mut dyn ConfigurationBuilder,
    ) -> Result<(), ConfIoError>;
}

/// Источник данных конфигурации (порт `ConfigurationSource`).
///
/// Потоки открываются в кодировке UTF-8 (как в `MuConfigurationFile` и
/// умолчании `FileConfigurationSource` оригинальной версии).
pub trait ConfigurationSource {
    /// Открывает поток чтения.
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода.
    fn reader(&self) -> io::Result<Box<dyn Read>>;

    /// Открывает поток записи (создаёт/усекает назначение).
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода.
    fn writer(&self) -> io::Result<Box<dyn Write>>;

    /// Возвращает `true`, если источник существует.
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода.
    fn exists(&self) -> io::Result<bool>;
}

/// Файловый источник конфигурации (порт `FileConfigurationSource`, UTF-8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileConfigurationSource {
    path: PathBuf,
}

impl FileConfigurationSource {
    /// Создаёт источник на файле `path`.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Возвращает путь к файлу источника.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl ConfigurationSource for FileConfigurationSource {
    fn reader(&self) -> io::Result<Box<dyn Read>> {
        Ok(Box::new(File::open(&self.path)?))
    }

    fn writer(&self) -> io::Result<Box<dyn Write>> {
        Ok(Box::new(File::create(&self.path)?))
    }

    fn exists(&self) -> io::Result<bool> {
        Ok(self.path.exists())
    }
}

/// Loader, наполняющий дерево конфигурации событиями builder-а
/// (`Configuration.ConfigurationLoader`).
struct Loader<'a> {
    configuration: &'a Configuration,
    root: Option<MutexGuard<'a, ConfigurationSection>>,
    sections: Vec<String>,
    started: bool,
    emit_events: bool,
}

impl<'a> Loader<'a> {
    const fn new(configuration: &'a Configuration) -> Self {
        Self { configuration, root: None, sections: Vec::new(), started: false, emit_events: false }
    }

    fn ensure_started(&self) -> Result<(), ConfIoError> {
        if self.started {
            Ok(())
        } else {
            Err(ConfIoError::Structure("Configuration hasn't been started.".to_owned()))
        }
    }
}

impl ConfigurationBuilder for Loader<'_> {
    fn start_configuration(&mut self) -> Result<(), ConfIoError> {
        self.sections.clear();
        self.emit_events = self.configuration.has_subscribers();
        self.root = Some(self.configuration.lock_root());
        self.started = true;
        Ok(())
    }

    fn end_configuration(&mut self) -> Result<(), ConfIoError> {
        self.ensure_started()?;
        if self.sections.is_empty() {
            self.started = false;
            self.root = None;
            Ok(())
        } else {
            Err(ConfIoError::Structure("Not all sections have been closed.".to_owned()))
        }
    }

    fn start_section(&mut self, name: &str) -> Result<(), ConfIoError> {
        self.ensure_started()?;
        self.sections.push(name.to_owned());
        let Self { root, sections, .. } = self;
        if let Some(root) = root.as_mut() {
            root.ensure_path(sections);
        }
        Ok(())
    }

    fn end_section(&mut self, name: &str) -> Result<(), ConfIoError> {
        self.ensure_started()?;
        match self.sections.pop() {
            None => Err(ConfIoError::Structure(format!("Section {name} was already closed."))),
            Some(open) if open != name => Err(ConfIoError::Structure(format!(
                "Section {name} is not the currently opened section."
            ))),
            Some(_) => Ok(()),
        }
    }

    fn add_variable(&mut self, name: &str, value: &str) -> Result<(), ConfIoError> {
        self.ensure_started()?;
        let Self { configuration, root, sections, emit_events, .. } = self;
        let changed =
            root.as_mut().is_some_and(|root| root.set_variable_at_path(sections, name, value));
        if changed && *emit_events {
            let full_name = if sections.is_empty() {
                name.to_owned()
            } else {
                format!("{}.{}", sections.join("."), name)
            };
            configuration.emit(&ConfigurationEvent::new(full_name, Some(value.to_owned())));
        }
        Ok(())
    }
}

/// Читает все байты из `input` и декодирует их как UTF-8.
pub fn read_utf8(input: &mut dyn Read) -> Result<String, ConfIoError> {
    let mut bytes = Vec::new();
    input.read_to_end(&mut bytes)?;
    String::from_utf8(bytes)
        .map_or_else(|_| Err(ConfIoError::format("invalid UTF-8", None, None)), Ok)
}

impl Configuration {
    /// Читает XML-конфигурацию из `input` (порт `Configuration.read(Reader)`).
    ///
    /// # Errors
    ///
    /// [`ConfIoError::Io`], [`ConfIoError::Format`] или
    /// [`ConfIoError::Structure`].
    pub fn read(&self, input: &mut dyn Read) -> Result<(), ConfIoError> {
        self.read_with(&mut XmlConfigurationReader::new(), input)
    }

    /// Читает конфигурацию из `input` указанным ридером.
    ///
    /// # Errors
    ///
    /// Ошибки ридера и builder-а.
    pub fn read_with(
        &self,
        reader: &mut dyn ConfigurationReader,
        input: &mut dyn Read,
    ) -> Result<(), ConfIoError> {
        let mut loader = Loader::new(self);
        reader.read(input, &mut loader)
    }

    /// Читает XML-конфигурацию из `source`.
    ///
    /// # Errors
    ///
    /// Ошибки открытия источника и разбора.
    pub fn read_from(&self, source: &dyn ConfigurationSource) -> Result<(), ConfIoError> {
        self.read_from_with(source, &mut XmlConfigurationReader::new())
    }

    /// Читает конфигурацию из `source` указанным ридером.
    ///
    /// # Errors
    ///
    /// Ошибки открытия источника, ридера и builder-а.
    pub fn read_from_with(
        &self,
        source: &dyn ConfigurationSource,
        reader: &mut dyn ConfigurationReader,
    ) -> Result<(), ConfIoError> {
        let mut input = source.reader()?;
        self.read_with(reader, &mut *input)
    }

    /// Пишет конфигурацию в XML с корневым элементом `prefs`.
    ///
    /// # Errors
    ///
    /// [`ConfIoError::Io`] или [`ConfIoError::Writer`].
    pub fn write(&self, output: &mut dyn Write) -> Result<(), ConfIoError> {
        self.write_xml(output, DEFAULT_ROOT_ELEMENT)
    }

    /// Пишет конфигурацию в XML с указанным корневым элементом.
    ///
    /// # Errors
    ///
    /// [`ConfIoError::Io`] или [`ConfIoError::Writer`].
    pub fn write_xml(&self, output: &mut dyn Write, root: &str) -> Result<(), ConfIoError> {
        let mut writer = XmlConfigurationWriter::with_root(output, root);
        self.write_with(&mut writer)
    }

    /// Передаёт структуру конфигурации в `builder` (порт
    /// `Configuration.write(ConfigurationBuilder)`).
    ///
    /// Пустые секции не передаются; переменные и секции обходятся в
    /// лексикографическом порядке.
    ///
    /// # Errors
    ///
    /// Ошибки, возвращённые `builder`.
    pub fn write_with(&self, builder: &mut dyn ConfigurationBuilder) -> Result<(), ConfIoError> {
        builder.start_configuration()?;
        {
            let root = self.lock_root();
            build_section(&root, builder)?;
        }
        builder.end_configuration()
    }

    /// Пишет XML-конфигурацию (`prefs`) в `source`.
    ///
    /// # Errors
    ///
    /// Ошибки открытия источника и записи.
    pub fn write_to(&self, source: &dyn ConfigurationSource) -> Result<(), ConfIoError> {
        self.write_to_xml(source, DEFAULT_ROOT_ELEMENT)
    }

    /// Пишет XML-конфигурацию с указанным корневым элементом в `source`.
    ///
    /// # Errors
    ///
    /// Ошибки открытия источника и записи.
    pub fn write_to_xml(
        &self,
        source: &dyn ConfigurationSource,
        root: &str,
    ) -> Result<(), ConfIoError> {
        let mut output = source.writer()?;
        self.write_xml(&mut *output, root)
    }
}

/// Рекурсивный обход секции для [`Configuration::write_with`].
fn build_section(
    section: &ConfigurationSection,
    builder: &mut dyn ConfigurationBuilder,
) -> Result<(), ConfIoError> {
    for name in section.variable_names() {
        if let Some(value) = section.get_variable(name) {
            builder.add_variable(name, value)?;
        }
    }
    for name in section.section_names() {
        if let Some(child) = section.get_section(name)
            && (child.has_variables() || child.has_sections())
        {
            builder.start_section(name)?;
            build_section(child, builder)?;
            builder.end_section(name)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_testkit::TempDir;
    use std::error::Error as _;
    use std::sync::mpsc::Receiver;

    use crate::event::ConfigurationEvent;

    fn error_kind(error: &ConfIoError) -> &'static str {
        match error {
            ConfIoError::Io(_) => "io",
            ConfIoError::Format { .. } => "format",
            ConfIoError::Structure(_) => "structure",
            ConfIoError::Writer(_) => "writer",
        }
    }

    #[test]
    fn display__every_variant__prints_message_and_location() {
        let io = ConfIoError::Io(io::Error::new(io::ErrorKind::NotFound, "gone"));
        assert_eq!(io.to_string(), "I/O error: gone");
        let both = ConfIoError::format("bad", Some(2), Some(5));
        assert_eq!(both.to_string(), "bad at line 2, column 5");
        assert_eq!(ConfIoError::format("bad", Some(3), None).to_string(), "bad at line 3");
        assert_eq!(ConfIoError::format("bad", None, Some(4)).to_string(), "bad at column 4");
        assert_eq!(ConfIoError::format("bad", None, None).to_string(), "bad");
        assert_eq!(ConfIoError::Structure("s".to_owned()).to_string(), "s");
        assert_eq!(ConfIoError::Writer("w".to_owned()).to_string(), "w");
    }

    #[test]
    fn source__io_error__returns_inner_error_only() {
        let error = ConfIoError::from(io::Error::new(io::ErrorKind::PermissionDenied, "no"));
        assert!(error.source().is_some());
        assert!(ConfIoError::Structure("x".to_owned()).source().is_none());
        assert!(ConfIoError::format("x", None, None).source().is_none());
        assert!(ConfIoError::Writer("x".to_owned()).source().is_none());
        assert_eq!(error_kind(&error), "io");
        assert_eq!(error_kind(&ConfIoError::format("x", None, None)), "format");
        assert_eq!(error_kind(&ConfIoError::Structure(String::new())), "structure");
        assert_eq!(error_kind(&ConfIoError::Writer(String::new())), "writer");
    }

    #[test]
    fn default_builder__all_callbacks__return_ok() {
        let mut builder = DefaultConfigurationBuilder;
        assert!(builder.start_configuration().is_ok());
        assert!(builder.start_section("s").is_ok());
        assert!(builder.add_variable("v", "x").is_ok());
        assert!(builder.end_section("s").is_ok());
        assert!(builder.end_configuration().is_ok());
        assert!(format!("{builder:?}").contains("DefaultConfigurationBuilder"));
        assert!(
            format!("{:?}", <DefaultConfigurationBuilder as Default>::default())
                .contains("Default")
        );
    }

    #[test]
    fn file_source__new_and_path__keeps_path() {
        let source = FileConfigurationSource::new("/tmp/example.xml");
        assert_eq!(source.path(), Path::new("/tmp/example.xml"));
        assert_eq!(source.clone(), source);
        assert!(format!("{source:?}").contains("example.xml"));
    }

    #[test]
    fn file_source__write_then_read_and_exists__roundtrips_bytes() {
        let dir = TempDir::new("file-source").expect("temp dir");
        let path = dir.path().join("prefs.xml");
        let source = FileConfigurationSource::new(&path);
        assert!(!source.exists().expect("exists"));
        {
            let mut writer = source.writer().expect("writer");
            writer.write_all(b"hello").expect("write");
        }
        assert!(source.exists().expect("exists"));
        let mut reader = source.reader().expect("reader");
        let mut data = String::new();
        reader.read_to_string(&mut data).expect("read");
        assert_eq!(data, "hello");
    }

    #[test]
    fn file_source__missing_file__reader_and_writer_errors() {
        let dir = TempDir::new("file-source-err").expect("temp dir");
        let missing = FileConfigurationSource::new(dir.path().join("missing/out.xml"));
        assert!(missing.reader().is_err());
        assert!(missing.writer().is_err());
        assert!(!missing.exists().expect("exists"));
    }

    #[test]
    fn read_utf8__valid_and_invalid_and_io__returns_text_or_error() {
        let mut valid: &[u8] = "привет".as_bytes();
        assert_eq!(read_utf8(&mut valid).expect("text"), "привет");
        let mut invalid: &[u8] = &[0xFF, 0xFE];
        let error = read_utf8(&mut invalid).expect_err("invalid utf8");
        assert!(matches!(error, ConfIoError::Format { line: None, column: None, .. }));
        let mut failing = FailingRead { fail_after: 1, read: 0 };
        assert!(matches!(read_utf8(&mut failing), Err(ConfIoError::Io(_))));
    }

    struct FailingRead {
        fail_after: usize,
        read: usize,
    }

    impl Read for FailingRead {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.read >= self.fail_after {
                return Err(io::Error::other("boom"));
            }
            self.read += 1;
            if let Some(first) = buf.first_mut() {
                *first = b'a';
            }
            Ok(1)
        }
    }

    struct RecordingBuilder {
        events: Vec<String>,
        fail_on: Option<&'static str>,
    }

    impl RecordingBuilder {
        fn new() -> Self {
            Self { events: Vec::new(), fail_on: None }
        }

        fn failing(on: &'static str) -> Self {
            Self { events: Vec::new(), fail_on: Some(on) }
        }

        fn record(&mut self, event: String) {
            self.events.push(event);
        }

        fn maybe_fail(&self, on: &'static str) -> Result<(), ConfIoError> {
            if self.fail_on == Some(on) {
                Err(ConfIoError::Structure(format!("fail {on}")))
            } else {
                Ok(())
            }
        }
    }

    impl ConfigurationBuilder for RecordingBuilder {
        fn start_configuration(&mut self) -> Result<(), ConfIoError> {
            self.maybe_fail("start_configuration")?;
            self.record("start".to_owned());
            Ok(())
        }

        fn end_configuration(&mut self) -> Result<(), ConfIoError> {
            self.maybe_fail("end_configuration")?;
            self.record("end".to_owned());
            Ok(())
        }

        fn start_section(&mut self, name: &str) -> Result<(), ConfIoError> {
            self.maybe_fail("start_section")?;
            self.record(format!("+{name}"));
            Ok(())
        }

        fn end_section(&mut self, name: &str) -> Result<(), ConfIoError> {
            self.maybe_fail("end_section")?;
            self.record(format!("-{name}"));
            Ok(())
        }

        fn add_variable(&mut self, name: &str, value: &str) -> Result<(), ConfIoError> {
            self.maybe_fail("add_variable")?;
            self.record(format!("{name}={value}"));
            Ok(())
        }
    }

    struct NoopReader;

    impl ConfigurationReader for NoopReader {
        fn read(
            &mut self,
            _input: &mut dyn Read,
            builder: &mut dyn ConfigurationBuilder,
        ) -> Result<(), ConfIoError> {
            builder.start_configuration()?;
            builder.end_configuration()
        }
    }

    #[test]
    fn read__xml_into_existing_configuration__emits_events_only_for_changes() {
        let config = Configuration::new();
        config.set_variable("a.b", "1");
        let receiver = config.subscribe();
        let xml = "<prefs><a><b>1</b><c>2</c></a><top>value</top></prefs>";
        config.read(&mut xml.as_bytes()).expect("read");
        assert_eq!(config.get_variable("a.c"), Some("2".to_owned()));
        assert_eq!(config.get_variable("top"), Some("value".to_owned()));
        assert_eq!(
            drain(&receiver),
            vec![
                ("a.c".to_owned(), Some("2".to_owned())),
                ("top".to_owned(), Some("value".to_owned())),
            ]
        );
    }

    #[test]
    fn read_with__custom_reader__invokes_builder() {
        let config = Configuration::new();
        let mut input: &[u8] = b"";
        let mut reader = NoopReader;
        config.read_with(&mut reader, &mut input).expect("read");
        assert_eq!(config.get_variable("x"), None);
    }

    #[test]
    fn loader__valid_sequence__creates_sections_and_events() {
        let config = Configuration::new();
        let receiver = config.subscribe();
        let mut loader = Loader::new(&config);
        loader.start_configuration().expect("start");
        loader.start_section("a").expect("section");
        loader.add_variable("b", "1").expect("var");
        loader.add_variable("b", "1").expect("same var");
        loader.add_variable("empty", "  ").expect("empty var");
        loader.end_section("a").expect("end section");
        loader.end_configuration().expect("end");
        assert_eq!(config.get_variable("a.b"), Some("1".to_owned()));
        let events: Vec<(String, Option<String>)> = drain(&receiver);
        assert_eq!(events, vec![("a.b".to_owned(), Some("1".to_owned()))]);
        assert!(!loader.started);
        drop(loader);
    }

    fn drain(receiver: &Receiver<ConfigurationEvent>) -> Vec<(String, Option<String>)> {
        let mut events = Vec::new();
        while let Ok(event) = receiver.try_recv() {
            events.push((event.variable().to_owned(), event.value().map(str::to_owned)));
        }
        events
    }

    #[test]
    fn loader__callbacks_before_start__structure_error() {
        let config = Configuration::new();
        let mut loader = Loader::new(&config);
        assert!(matches!(loader.end_configuration(), Err(ConfIoError::Structure(_))));
        assert!(matches!(loader.start_section("a"), Err(ConfIoError::Structure(_))));
        assert!(matches!(loader.end_section("a"), Err(ConfIoError::Structure(_))));
        assert!(matches!(loader.add_variable("v", "x"), Err(ConfIoError::Structure(_))));
        drop(loader);
    }

    #[test]
    fn loader__bad_end_sequences__structure_errors() {
        let config = Configuration::new();
        let mut loader = Loader::new(&config);
        loader.start_configuration().expect("start");
        assert_eq!(
            loader.end_section("a").expect_err("already closed").to_string(),
            "Section a was already closed."
        );
        loader.start_section("a").expect("start section");
        assert_eq!(
            loader.end_section("b").expect_err("wrong name").to_string(),
            "Section b is not the currently opened section."
        );
        loader.start_section("a").expect("start again");
        assert_eq!(
            loader.end_configuration().expect_err("unclosed").to_string(),
            "Not all sections have been closed."
        );
        drop(loader);
    }

    #[test]
    fn loader__empty_section__creates_empty_tree_and_is_skipped_on_write() {
        let config = Configuration::new();
        let mut loader = Loader::new(&config);
        loader.start_configuration().expect("start");
        loader.start_section("a").expect("section");
        loader.end_section("a").expect("end section");
        loader.end_configuration().expect("end");
        drop(loader);
        assert!(config.lock_root().get_section("a").is_some());
        let mut builder = RecordingBuilder::new();
        config.write_with(&mut builder).expect("write");
        assert_eq!(builder.events, ["start", "end"]);
    }

    #[test]
    fn write_with__nested_config__emits_sorted_events_and_skips_empty_sections() {
        let config = Configuration::new();
        config.set_variable("z.b", "2");
        config.set_variable("z.a", "1");
        config.set_variable("a", "top");
        config.set_variable("empty.inner.only", "");
        let mut builder = RecordingBuilder::new();
        config.write_with(&mut builder).expect("write");
        assert_eq!(
            builder.events,
            ["start", "a=top", "+empty", "-empty", "+z", "a=1", "b=2", "-z", "end"]
        );
    }

    #[test]
    fn write_with__parser_errors__propagated_from_every_callback() {
        let config = Configuration::new();
        config.set_variable("a.b", "1");
        for fail_on in [
            "start_configuration",
            "start_section",
            "add_variable",
            "end_section",
            "end_configuration",
        ] {
            let mut builder = RecordingBuilder::failing(fail_on);
            let error = config.write_with(&mut builder).expect_err("must fail");
            assert_eq!(error.to_string(), format!("fail {fail_on}"));
        }
    }

    struct FailingSource {
        fail_reader: bool,
        fail_writer: bool,
    }

    impl ConfigurationSource for FailingSource {
        fn reader(&self) -> io::Result<Box<dyn Read>> {
            if self.fail_reader {
                Err(io::Error::other("reader"))
            } else {
                Ok(Box::new(&b"<prefs/>"[..]))
            }
        }

        fn writer(&self) -> io::Result<Box<dyn Write>> {
            if self.fail_writer {
                Err(io::Error::other("writer"))
            } else {
                Ok(Box::new(Vec::<u8>::new()))
            }
        }

        fn exists(&self) -> io::Result<bool> {
            Ok(true)
        }
    }

    #[test]
    fn read_and_write_with_source__success_and_errors() {
        let config = Configuration::new();
        let ok = FailingSource { fail_reader: false, fail_writer: false };
        assert!(ok.exists().expect("exists"));
        config.read_from(&ok).expect("read");
        config.set_variable("a", "1");
        config.write(&mut Vec::new()).expect("write default");
        config.write_to(&ok).expect("write");
        config.write_to_xml(&ok, "preferences").expect("write xml");
        let bad_read = FailingSource { fail_reader: true, fail_writer: false };
        assert_eq!(config.read_from(&bad_read).expect_err("read").to_string(), "I/O error: reader");
        assert!(config.read_from_with(&bad_read, &mut NoopReader).is_err());
        let bad_write = FailingSource { fail_reader: false, fail_writer: true };
        assert_eq!(
            config.write_to(&bad_write).expect_err("write").to_string(),
            "I/O error: writer"
        );
        assert!(config.write_to_xml(&bad_write, "x").is_err());
    }

    #[test]
    fn build_section__section_with_only_empty_child__emits_parent() {
        let config = Configuration::new();
        config.set_variable("outer.inner.var", "");
        let mut builder = RecordingBuilder::new();
        config.write_with(&mut builder).expect("write");
        assert_eq!(builder.events, ["start", "+outer", "-outer", "end"]);
    }
}
