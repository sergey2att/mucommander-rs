//! Запись XML в формате `commons-util::xml` (`XmlAttributes`, `XmlWriter`).
//!
//! Вывод побайтово повторяет Java-оригинал: XML-декларация UTF-8, отступ
//! в 4 пробела на уровень, переводы строк `\n`, экранирование `& " ' < >`
//! в атрибутах и CDATA. В отличие от Java-класса здесь нет перегрузок —
//! варианты `startElement`/`writeStandAloneElement` разведены по именам.
//!
//! В Java `XmlAttributes` хранил имена в `LinkedList` и значения в
//! `Hashtable`, поэтому повторное добавление имени печатало атрибут дважды;
//! здесь повторное `add` обновляет значение, сохраняя исходный порядок.

use std::io::{self, Write};

const OFFSET_INCREMENT: usize = 4;

/// Идентификатор публично доступных документов (`availability` в DOCTYPE).
pub const AVAILABILITY_PUBLIC: &str = "PUBLIC";
/// Идентификатор системных ресурсов (`availability` в DOCTYPE).
pub const AVAILABILITY_SYSTEM: &str = "SYSTEM";
/// Кодировка по умолчанию в XML-декларации.
pub const DEFAULT_ENCODING: &str = "UTF-8";

/// Упорядоченный набор XML-атрибутов (порт `XmlAttributes`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XmlAttributes {
    entries: Vec<(String, String)>,
}

impl XmlAttributes {
    /// Создаёт пустой набор атрибутов.
    #[must_use]
    pub const fn new() -> Self {
        Self { entries: Vec::new() }
    }

    /// Добавляет атрибут или обновляет значение существующего атрибута.
    pub fn add(&mut self, name: impl Into<String>, value: impl Into<String>) {
        let name = name.into();
        let value = value.into();
        if let Some(index) = self.entries.iter().position(|(existing, _)| *existing == name) {
            self.entries[index].1 = value;
        } else {
            self.entries.push((name, value));
        }
    }

    /// Возвращает значение атрибута по имени.
    #[must_use]
    pub fn get_value(&self, name: &str) -> Option<&str> {
        self.entries.iter().find(|(existing, _)| existing == name).map(|(_, value)| value.as_str())
    }

    /// Удаляет все атрибуты.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Возвращает имена атрибутов в порядке добавления.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|(name, _)| name.as_str())
    }
}

impl Default for XmlAttributes {
    fn default() -> Self {
        Self::new()
    }
}

/// Экранирует специальные XML-символы (`& " ' < >`).
///
/// # Examples
///
/// ```
/// use mc_util::xml::escape;
///
/// assert_eq!(escape("&\"'<>"), "&amp;&quot;&apos;&lt;&gt;");
/// ```
#[must_use]
pub fn escape(data: &str) -> String {
    let mut out = String::with_capacity(data.len());
    for ch in data.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            other => out.push(other),
        }
    }
    out
}

/// Писатель pretty-printed XML (порт `XmlWriter`).
///
/// При создании [`XmlWriter::new`] печатает XML-декларацию с `UTF-8`.
/// Методы возвращают ошибку [`std::io::Error`] без «проглатывания», в отличие
/// от Java `PrintWriter` с `checkError()`.
pub struct XmlWriter<W: Write> {
    out: W,
    offset: usize,
    print_indentation: bool,
}

impl<W: Write> XmlWriter<W> {
    /// Создаёт писатель и печатает XML-декларацию `<?xml version="1.0" encoding="UTF-8"?>`.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку записи заголовка в `out`.
    pub fn new(mut out: W) -> io::Result<Self> {
        out.write_all(b"<?xml version=\"1.0\" encoding=\"")?;
        out.write_all(DEFAULT_ENCODING.as_bytes())?;
        out.write_all(b"\"?>\n")?;
        Ok(Self { out, offset: 0, print_indentation: false })
    }

    /// Возвращает исходный писатель (полезно для извлечения буфера или файла).
    #[must_use]
    pub fn into_inner(self) -> W {
        self.out
    }

    /// Печатает DOCTYPE-декларацию: `<!DOCTYPE top availability "description" "url">`.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку записи в `out`.
    pub fn write_doc_type(
        &mut self,
        top_element: &str,
        availability: &str,
        description: Option<&str>,
        url: Option<&str>,
    ) -> io::Result<()> {
        write!(self.out, "<!DOCTYPE {top_element} {availability}")?;
        if let Some(description) = description {
            write!(self.out, " \"{description}\"")?;
        }
        if let Some(url) = url {
            write!(self.out, " \"{url}\"")?;
        }
        self.out.write_all(b">\n")
    }

    /// Открывает элемент без атрибутов и без перевода строки после него.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку записи в `out`.
    pub fn start_element(&mut self, name: &str) -> io::Result<()> {
        self.start_element_impl(name, false, None, false)
    }

    /// Открывает элемент без атрибутов; `line_break` печатает `\n` после тега.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку записи в `out`.
    pub fn start_element_line_break(&mut self, name: &str, line_break: bool) -> io::Result<()> {
        self.start_element_impl(name, false, None, line_break)
    }

    /// Открывает элемент с атрибутами и без перевода строки после него.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку записи в `out`.
    pub fn start_element_with_attributes(
        &mut self,
        name: &str,
        attributes: &XmlAttributes,
    ) -> io::Result<()> {
        self.start_element_impl(name, false, Some(attributes), false)
    }

    /// Открывает элемент с атрибутами; `line_break` печатает `\n` после тега.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку записи в `out`.
    pub fn start_element_with_attributes_line_break(
        &mut self,
        name: &str,
        attributes: &XmlAttributes,
        line_break: bool,
    ) -> io::Result<()> {
        self.start_element_impl(name, false, Some(attributes), line_break)
    }

    /// Пишет самозакрывающийся элемент без атрибутов (`<name/>\n`).
    ///
    /// # Errors
    ///
    /// Возвращает ошибку записи в `out`.
    pub fn write_standalone_element(&mut self, name: &str) -> io::Result<()> {
        self.start_element_impl(name, true, None, true)
    }

    /// Пишет самозакрывающийся элемент с атрибутами (`<name .../>\n`).
    ///
    /// # Errors
    ///
    /// Возвращает ошибку записи в `out`.
    pub fn write_standalone_element_with_attributes(
        &mut self,
        name: &str,
        attributes: &XmlAttributes,
    ) -> io::Result<()> {
        self.start_element_impl(name, true, Some(attributes), true)
    }

    /// Закрывает элемент (`</name>\n`) и уменьшает отступ.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку записи в `out`.
    pub fn end_element(&mut self, name: &str) -> io::Result<()> {
        self.offset = self.offset.saturating_sub(OFFSET_INCREMENT);
        self.indent()?;
        write!(self.out, "</{name}>")?;
        self.println()
    }

    /// Пишет экранированный текст CDATA (без перевода строки).
    ///
    /// # Errors
    ///
    /// Возвращает ошибку записи в `out`.
    pub fn write_cdata(&mut self, cdata: &str) -> io::Result<()> {
        self.indent()?;
        self.out.write_all(escape(cdata).as_bytes())
    }

    /// Пишет однострочный комментарий (`<!-- comment -->\n`).
    ///
    /// # Errors
    ///
    /// Возвращает ошибку записи в `out`.
    pub fn write_comment_line(&mut self, comment: &str) -> io::Result<()> {
        write!(self.out, "<!-- {comment} -->")?;
        self.println()
    }

    /// Печатает перевод строки; следующий элемент/текст будет с отступом.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку записи в `out`.
    pub fn println(&mut self) -> io::Result<()> {
        self.out.write_all(b"\n")?;
        self.print_indentation = true;
        Ok(())
    }

    fn start_element_impl(
        &mut self,
        name: &str,
        is_standalone: bool,
        attributes: Option<&XmlAttributes>,
        line_break: bool,
    ) -> io::Result<()> {
        self.indent()?;
        write!(self.out, "<{name}")?;
        if let Some(attributes) = attributes {
            for (attr_name, attr_value) in &attributes.entries {
                write!(self.out, " {attr_name}=\"")?;
                self.out.write_all(escape(attr_value).as_bytes())?;
                self.out.write_all(b"\"")?;
            }
        }
        if is_standalone {
            self.out.write_all(b"/>")?;
        } else {
            self.out.write_all(b">")?;
            self.offset += OFFSET_INCREMENT;
        }
        if line_break {
            self.println()?;
        }
        Ok(())
    }

    fn indent(&mut self) -> io::Result<()> {
        if self.print_indentation {
            for _ in 0..self.offset {
                self.out.write_all(b" ")?;
            }
            self.print_indentation = false;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;

    fn writer() -> XmlWriter<Vec<u8>> {
        XmlWriter::new(Vec::new()).expect("header write to Vec cannot fail")
    }

    fn into_string(writer: XmlWriter<Vec<u8>>) -> String {
        String::from_utf8(writer.into_inner()).expect("XML output is valid UTF-8")
    }

    struct FailingWriter {
        fail_after: usize,
        written: usize,
    }

    impl Write for FailingWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            let remaining = self.fail_after.saturating_sub(self.written);
            if remaining == 0 {
                return Err(io::Error::other("boom"));
            }
            let take = buf.len().min(remaining);
            self.written += take;
            Ok(take)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn new__empty_output__writes_xml_declaration() {
        let writer = writer();
        assert_eq!(into_string(writer), "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    }

    #[test]
    fn new__failing_writer__returns_error() {
        let mut failing = FailingWriter { fail_after: 0, written: 0 };
        failing.flush().expect("flush is ok");
        assert!(XmlWriter::new(failing).is_err());
    }

    #[test]
    fn escape__special_chars__replaced_with_entities() {
        assert_eq!(escape("&\"'<>"), "&amp;&quot;&apos;&lt;&gt;");
        assert_eq!(escape("plain text"), "plain text");
        assert_eq!(escape("a & b > c"), "a &amp; b &gt; c");
    }

    #[test]
    fn xml_attributes__add_get_clear__tracks_values() {
        let mut attributes = XmlAttributes::new();
        assert_eq!(attributes.get_value("attribute1"), None);
        assert_eq!(attributes.names().count(), 0);

        attributes.add("attribute1", "value1");
        attributes.add("attribute2", "value2");
        assert_eq!(attributes.get_value("attribute1"), Some("value1"));
        assert_eq!(attributes.get_value("attribute2"), Some("value2"));
        assert_eq!(attributes.names().collect::<Vec<_>>(), ["attribute1", "attribute2"]);

        attributes.add("attribute1", "value3");
        assert_eq!(attributes.get_value("attribute1"), Some("value3"));
        assert_eq!(attributes.names().collect::<Vec<_>>(), ["attribute1", "attribute2"]);

        attributes.clear();
        assert_eq!(attributes.get_value("attribute1"), None);
        assert_eq!(attributes.names().count(), 0);
    }

    #[test]
    fn xml_attributes__derived_traits__debug_clone_default_eq() {
        let mut attributes = XmlAttributes::default();
        attributes.add("a", "1");
        let clone = attributes.clone();
        assert_eq!(attributes, clone);
        assert_ne!(attributes, XmlAttributes::new());
        assert_eq!(format!("{attributes:?}"), "XmlAttributes { entries: [(\"a\", \"1\")] }");
    }

    #[test]
    fn write_doc_type__full_and_minimal__prints_expected() {
        let mut writer = writer();
        writer
            .write_doc_type(
                "root",
                AVAILABILITY_PUBLIC,
                Some("description"),
                Some("http://example.com/dtd"),
            )
            .expect("write doc type");
        writer.write_doc_type("root", AVAILABILITY_SYSTEM, None, None).expect("write doc type");
        writer.write_doc_type("root", AVAILABILITY_PUBLIC, Some("desc"), None).expect("doc type");
        writer.write_doc_type("root", AVAILABILITY_PUBLIC, None, Some("url")).expect("doc type");
        let xml = into_string(writer);
        assert_eq!(
            xml,
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <!DOCTYPE root PUBLIC \"description\" \"http://example.com/dtd\">\n\
             <!DOCTYPE root SYSTEM>\n\
             <!DOCTYPE root PUBLIC \"desc\">\n\
             <!DOCTYPE root PUBLIC \"url\">\n"
        );
    }

    #[test]
    fn start_element__nested_elements__indented_by_four_spaces() {
        let mut writer = writer();
        writer.start_element("root").expect("start root");
        writer.println().expect("println");
        writer.start_element("child").expect("start child");
        writer.start_element_line_break("leaf", true).expect("start leaf");
        writer.end_element("leaf").expect("end leaf");
        writer.end_element("child").expect("end child");
        writer.end_element("root").expect("end root");
        assert_eq!(
            into_string(writer),
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <root>\n\
             \x20   <child><leaf>\n\
             \x20       </leaf>\n\
             \x20   </child>\n\
             </root>\n"
        );
    }

    #[test]
    fn start_element_line_break__false__no_newline() {
        let mut writer = writer();
        writer.start_element_line_break("a", false).expect("start a");
        writer.end_element("a").expect("end a");
        let xml = into_string(writer);
        assert!(xml.ends_with("<a></a>\n"));
    }

    #[test]
    fn start_element_with_attributes__escaped_values__printed_in_order() {
        let mut attributes = XmlAttributes::new();
        attributes.add("entities", "&\"'<>");
        attributes.add("second", "value");
        let mut writer = writer();
        writer.start_element_with_attributes("root", &attributes).expect("start with attrs");
        writer.write_cdata("&\"'<>").expect("cdata");
        writer.end_element("root").expect("end root");
        let xml = into_string(writer);
        assert_eq!(
            xml,
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <root entities=\"&amp;&quot;&apos;&lt;&gt;\" second=\"value\">&amp;&quot;&apos;&lt;&gt;</root>\n"
        );
    }

    #[test]
    fn start_element_with_attributes_line_break__true__newline_after_tag() {
        let mut attributes = XmlAttributes::new();
        attributes.add("a", "1");
        let mut writer = writer();
        writer
            .start_element_with_attributes_line_break("root", &attributes, true)
            .expect("start root");
        writer.write_cdata("text").expect("cdata");
        let xml = into_string(writer);
        assert!(xml.ends_with("<root a=\"1\">\n    text"));
    }

    #[test]
    fn write_standalone_element__with_and_without_attributes__self_closing() {
        let mut attributes = XmlAttributes::new();
        attributes.add("value", "x");
        let mut writer = writer();
        writer.start_element("root").expect("start root");
        writer.println().expect("println");
        writer.write_standalone_element("empty").expect("standalone");
        writer
            .write_standalone_element_with_attributes("attr", &attributes)
            .expect("standalone attrs");
        writer.end_element("root").expect("end root");
        assert_eq!(
            into_string(writer),
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <root>\n\
             \x20   <empty/>\n\
             \x20   <attr value=\"x\"/>\n\
             </root>\n"
        );
    }

    #[test]
    fn write_comment_line__comment__surrounded_and_newline() {
        let mut writer = writer();
        writer.write_comment_line("hello").expect("comment");
        writer.write_cdata("after").expect("cdata");
        assert_eq!(
            into_string(writer),
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- hello -->\nafter"
        );
    }

    #[test]
    fn end_element__unbalanced__does_not_underflow() {
        let mut writer = writer();
        writer.end_element("root").expect("end root");
        assert_eq!(into_string(writer), "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n</root>\n");
    }

    #[test]
    fn write_cdata__failing_writer__returns_error() {
        let header = b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n".len();
        let failing = FailingWriter { fail_after: header, written: 0 };
        let mut writer = XmlWriter::new(failing).expect("header fits");
        assert!(writer.write_cdata("data").is_err());
    }
}
