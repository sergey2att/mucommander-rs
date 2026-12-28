//! Определение MIME-типа по расширению (`MimeTypes` Java-оригинала).
//!
//! Таблица расширений встроена из `resources/mime.types` (копия ресурса
//! `com/mucommander/commons/file/mime.types` Java-оригинала) через
//! `include_str!`: глобального classpath/`ResourceLoader` в Rust нет.
//! Формат строки — `mime/type ext1 ext2 ...`; как и в Java, последующие
//! записи расширения перекрывают предыдущие.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::file::FileHandle;

/// Встроенная таблица MIME-типов (ресурс `mime.types` Java-оригинала).
const MIME_TYPES_RESOURCE: &str = include_str!("../resources/mime.types");

/// MIME-тип файла по расширению имени (`MimeTypes.getMimeType`).
///
/// Возвращает `None` для каталогов, файлов без расширения и неизвестных
/// расширений.
#[must_use]
pub fn mime_type(file: &FileHandle) -> Option<&'static str> {
    if file.is_directory() {
        return None;
    }
    let name = file.name();
    let position = name.rfind('.')?;
    let extension = name[position + 1..].to_lowercase();
    lookup_table().get(extension.as_str()).copied()
}

fn lookup_table() -> &'static HashMap<&'static str, &'static str> {
    static TABLE: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    TABLE.get_or_init(|| parse_mime_types(MIME_TYPES_RESOURCE))
}

/// Разбирает `mime.types`: первая лексема строки — MIME-тип, остальные —
/// расширения. Пустые строки и строки без расширений пропускаются.
fn parse_mime_types(text: &'static str) -> HashMap<&'static str, &'static str> {
    let mut table = HashMap::new();
    for line in text.lines() {
        let mut tokens = line.split_whitespace();
        let Some(description) = tokens.next() else {
            continue;
        };
        for extension in tokens {
            table.insert(extension, description);
        }
    }
    table
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file_url::FileUrl;
    use crate::scheme::SchemeRegistry;
    use crate::test_support::CountingFile;
    use std::sync::Arc;

    fn handle(name: &str, directory: bool) -> FileHandle {
        let registry = SchemeRegistry::with_builtin_handlers("");
        let url = FileUrl::parse(&format!("file:///some/dir/{name}"), &registry).expect("url");
        let file = CountingFile::new(url, true).with_directory(directory);
        FileHandle::new(Arc::new(file))
    }

    #[test]
    fn parse_mime_types__blank_short_and_duplicate_lines__matches_java_hashtable() {
        let table =
            parse_mime_types("a/first\tone two\n\n   \nonly-description\nb/second   two\tthree\n");
        assert_eq!(table.get("one"), Some(&"a/first"));
        assert_eq!(table.get("two"), Some(&"b/second"));
        assert_eq!(table.get("three"), Some(&"b/second"));
        assert_eq!(table.len(), 3);
    }

    #[test]
    fn mime_type__known_extension_case_insensitive__returns_mime_type() {
        assert_eq!(mime_type(&handle("report.txt", false)), Some("text/plain"));
        assert_eq!(mime_type(&handle("photo.JPG", false)), Some("image/jpeg"));
        assert_eq!(mime_type(&handle("archive.tar", false)), Some("application/x-tar"));
        assert_eq!(mime_type(&handle("app.zip", false)), Some("application/zip"));
    }

    #[test]
    fn mime_type__directory_or_unknown_or_no_extension__returns_none() {
        assert_eq!(mime_type(&handle("folder.txt", true)), None);
        assert_eq!(mime_type(&handle("README", false)), None);
        assert_eq!(mime_type(&handle("file.", false)), None);
        assert_eq!(mime_type(&handle(".bashrc", false)), None);
        assert_eq!(mime_type(&handle("file.unknownext", false)), None);
    }
}
