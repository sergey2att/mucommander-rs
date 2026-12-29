//! Метаданные файлов macOS (`XAttrUtils`, `OSXFileUtils` Java-оригинала):
//! расширенные атрибуты, комментарий Finder/Spotlight и его разбор из
//! бинарного plist.
//!
//! Java-оригинал читает комментарий через `getxattr` и `dd-plist`
//! (`BinaryPropertyListParser.parse` + приведение к `NSString`). В порте
//! xattr идут через [`SystemProbe`] (`mc-sys-fs`), а бинарный plist
//! разбирается минимальным собственным парсером
//! [`parse_binary_plist_string`] (новых зависимостей нет). Нестроковый
//! объект верхнего уровня в Java давал `ClassCastException`, в порте —
//! `None` (`docs/BACKLOG.md` #80).

use std::path::Path;

use crate::applescript::{escape_string, execute};
use crate::probe::SystemProbe;

/// Ключ расширенного атрибута с комментарием Finder/Spotlight
/// (`XAttrUtils.COMMENT`).
pub const COMMENT_PROPERTY_NAME: &str = "com.apple.metadata:kMDItemFinderComment";

/// Ключ расширенного атрибута с тегами пользователя
/// (`OSXDesktopAdapter.TAGS_PROPERTY_NAME`).
pub const TAGS_PROPERTY_NAME: &str = "com.apple.metadata:_kMDItemUserTags";

/// Шаблон `AppleScript` для установки комментария файла
/// (`OSXFileUtils.SET_COMMENT_APPLESCRIPT`): первый `%s` — путь, второй —
/// комментарий.
pub const SET_COMMENT_APPLESCRIPT: &str =
    "tell application \"Finder\" to set comment of file {posix file \"%s\"} to \"%s\"";

/// Читает расширенный атрибут (`XAttrUtils.read`).
///
/// Как и в Java-оригинале, пустое значение (`bufferLength <= 0`) и
/// отсутствующий атрибут дают `None`.
#[must_use]
pub fn read_xattr(probe: &dyn SystemProbe, path: &Path, key: &str) -> Option<Vec<u8>> {
    let value = probe.xattr_read(path, key)?;
    if value.is_empty() { None } else { Some(value) }
}

/// Записывает расширенный атрибут (`XAttrUtils.write`); возвращает результат
/// записи (в Java ошибка игнорируется).
pub fn write_xattr(probe: &dyn SystemProbe, path: &Path, key: &str, value: &[u8]) -> bool {
    probe.xattr_write(path, key, value)
}

/// Возвращает комментарий Finder/Spotlight файла (`OSXFileUtils.getSpotlightComment`).
///
/// `None`, если атрибута нет, он пуст или не является строкой бинарного
/// plist (в Java ошибка разбора логируется и возвращается `null`).
#[must_use]
pub fn spotlight_comment(probe: &dyn SystemProbe, path: &Path) -> Option<String> {
    let bytes = read_xattr(probe, path, COMMENT_PROPERTY_NAME)?;
    let comment = parse_binary_plist_string(&bytes);
    if comment.is_none() {
        tracing::error!(path = %path.display(), "failed to read Finder comment");
    }
    comment
}

/// Строит `AppleScript` установки комментария файла
/// (`OSXFileUtils.SET_COMMENT_APPLESCRIPT`).
///
/// Путь и комментарий экранируются для строкового литерала `AppleScript`.
#[must_use]
pub fn set_comment_script(path: &str, comment: &str) -> String {
    SET_COMMENT_APPLESCRIPT.replacen("%s", &escape_string(path), 1).replacen(
        "%s",
        &escape_string(comment),
        1,
    )
}

/// Устанавливает комментарий файла через Finder
/// (`OSXDesktopAdapter.setFileComment`).
pub fn set_file_comment(probe: &dyn SystemProbe, path: &str, comment: &str) -> bool {
    execute(probe, &set_comment_script(path, comment), None)
}

/// Извлекает строку верхнего уровня из бинарного plist (`bplist00`).
///
/// Поддерживаются строковые объекты ASCII (`0x5*`), UTF-16BE (`0x6*`) и
/// UTF-8 (`0x7*`), включая расширенную длину (`0xF` + целочисленный объект
/// `0x1*`). Любой другой объект, повреждённый заголовок, смещения или длина
/// дают `None`. Непарные UTF-16-суррогаты и невалидный UTF-8 заменяются на
/// `U+FFFD` (как декодирование Java `new String(..., charset)`).
#[must_use]
pub fn parse_binary_plist_string(bytes: &[u8]) -> Option<String> {
    const MAGIC: &[u8; 8] = b"bplist00";
    const TRAILER: usize = 32;

    if bytes.len() < MAGIC.len() + TRAILER || &bytes[..MAGIC.len()] != MAGIC {
        return None;
    }
    let trailer = &bytes[bytes.len() - TRAILER..];
    let offset_int_size = usize::from(trailer[6]);
    if offset_int_size == 0 || offset_int_size > 8 {
        return None;
    }
    let num_objects = usize::try_from(read_be_uint(&trailer[8..16])?).ok()?;
    let top_object = usize::try_from(read_be_uint(&trailer[16..24])?).ok()?;
    let offset_table_offset = usize::try_from(read_be_uint(&trailer[24..32])?).ok()?;
    if num_objects == 0 || top_object >= num_objects {
        return None;
    }
    let table_limit = bytes.len().checked_sub(TRAILER)?;
    if offset_table_offset < MAGIC.len() || offset_table_offset > table_limit {
        return None;
    }
    let table_size = num_objects.checked_mul(offset_int_size)?;
    if offset_table_offset.checked_add(table_size)? > table_limit {
        return None;
    }
    let offset_position =
        offset_table_offset.checked_add(top_object.checked_mul(offset_int_size)?)?;
    let object_offset =
        usize::try_from(read_be_uint(&bytes[offset_position..offset_position + offset_int_size])?)
            .ok()?;
    if object_offset < MAGIC.len() || object_offset >= offset_table_offset {
        return None;
    }
    parse_string_object(bytes, object_offset, offset_table_offset)
}

fn read_be_uint(bytes: &[u8]) -> Option<u64> {
    if bytes.is_empty() || bytes.len() > 8 {
        return None;
    }
    let mut value = 0_u64;
    for &byte in bytes {
        value = (value << 8) | u64::from(byte);
    }
    Some(value)
}

fn parse_string_object(bytes: &[u8], object_offset: usize, limit: usize) -> Option<String> {
    let marker = *bytes.get(object_offset)?;
    let kind = marker & 0xF0;
    let low = marker & 0x0F;
    if !matches!(kind, 0x50 | 0x60 | 0x70) {
        return None;
    }
    let (length, data_offset) = if low == 0x0F {
        let int_marker = *bytes.get(object_offset + 1)?;
        if int_marker & 0xF0 != 0x10 {
            return None;
        }
        // Стандартный plist хранит длину в 1, 2, 4 или 8 байтах; 16-байтовые
        // целые не поддерживаются.
        let int_size = 1_usize.checked_shl(u32::from(int_marker & 0x0F))?;
        if int_size > 8 {
            return None;
        }
        let int_start = object_offset + 2;
        let int_end = int_start.checked_add(int_size)?;
        let length = usize::try_from(read_be_uint(bytes.get(int_start..int_end)?)?).ok()?;
        (length, int_end)
    } else {
        (usize::from(low), object_offset + 1)
    };
    let unit = if kind == 0x60 { 2 } else { 1 };
    let data_length = length.checked_mul(unit)?;
    let data_end = data_offset.checked_add(data_length)?;
    if data_end > limit {
        return None;
    }
    let data = bytes.get(data_offset..data_end)?;
    match kind {
        0x50 => Some(
            data.iter()
                .map(|&byte| if byte.is_ascii() { char::from(byte) } else { '\u{FFFD}' })
                .collect(),
        ),
        0x60 => {
            let units: Vec<u16> =
                data.as_chunks::<2>().0.iter().map(|chunk| u16::from_be_bytes(*chunk)).collect();
            Some(String::from_utf16_lossy(&units))
        }
        0x70 => Some(String::from_utf8_lossy(data).into_owned()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::ScriptResult;
    use crate::test_support::MockProbe;

    /// Собирает валидный `bplist00` с единственным строковым объектом.
    fn single_object_plist(object: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"bplist00");
        let object_offset = bytes.len();
        bytes.extend_from_slice(object);
        let offset_table_offset = bytes.len();
        bytes.push(u8::try_from(object_offset).expect("small object offset"));
        let mut trailer = [0_u8; 32];
        trailer[6] = 1; // offsetIntSize
        trailer[7] = 1; // objectRefSize
        trailer[8..16].copy_from_slice(&1_u64.to_be_bytes()); // numObjects
        trailer[16..24].copy_from_slice(&0_u64.to_be_bytes()); // topObject
        trailer[24..32].copy_from_slice(&(offset_table_offset as u64).to_be_bytes());
        bytes.extend_from_slice(&trailer);
        bytes
    }

    #[test]
    fn parse_binary_plist_string__ascii_utf16_utf8__decodes() {
        let mut ascii = vec![0x50 | 5];
        ascii.extend_from_slice(b"hello");
        assert_eq!(
            parse_binary_plist_string(&single_object_plist(&ascii)).as_deref(),
            Some("hello")
        );

        let mut utf16 = vec![0x60 | 2];
        utf16.extend_from_slice(&[0x04, 0x1F, 0x04, 0x40]);
        assert_eq!(parse_binary_plist_string(&single_object_plist(&utf16)).as_deref(), Some("Пр"));

        let mut utf8 = vec![0x70 | 0x0C];
        utf8.extend_from_slice("привет".as_bytes());
        assert_eq!(
            parse_binary_plist_string(&single_object_plist(&utf8)).as_deref(),
            Some("привет")
        );
    }

    #[test]
    fn parse_binary_plist_string__extended_length__decodes() {
        let text = "0123456789abcdefghij"; // 20 символов > 15
        let mut object = vec![0x5F, 0x10, 20];
        object.extend_from_slice(text.as_bytes());
        assert_eq!(parse_binary_plist_string(&single_object_plist(&object)).as_deref(), Some(text));

        // Расширенная длина двумя байтами (0x11 = 2 байта).
        let mut object = vec![0x5F, 0x11, 0, 20];
        object.extend_from_slice(text.as_bytes());
        assert_eq!(parse_binary_plist_string(&single_object_plist(&object)).as_deref(), Some(text));
    }

    #[test]
    fn parse_binary_plist_string__surrogates_and_invalid_bytes__use_replacement() {
        // Суррогатная пара 😀 в UTF-16BE.
        let mut utf16 = vec![0x60 | 2];
        utf16.extend_from_slice(&[0xD8, 0x3D, 0xDE, 0x00]);
        assert_eq!(parse_binary_plist_string(&single_object_plist(&utf16)).as_deref(), Some("😀"));

        // Одиночный суррогат заменяется на U+FFFD.
        let mut lone = vec![0x60 | 1];
        lone.extend_from_slice(&[0xD8, 0x3D]);
        assert_eq!(
            parse_binary_plist_string(&single_object_plist(&lone)).as_deref(),
            Some("\u{FFFD}")
        );

        // Высокий байт в ASCII-строке заменяется.
        let ascii = vec![0x50 | 2, b'a', 0xFF];
        assert_eq!(
            parse_binary_plist_string(&single_object_plist(&ascii)).as_deref(),
            Some("a\u{FFFD}")
        );

        // Невалидный UTF-8 заменяется.
        let utf8 = vec![0x70 | 2, 0xFF, 0xFE];
        assert_eq!(
            parse_binary_plist_string(&single_object_plist(&utf8)).as_deref(),
            Some("\u{FFFD}\u{FFFD}")
        );
    }

    #[test]
    fn parse_binary_plist_string__invalid_input__returns_none() {
        assert_eq!(parse_binary_plist_string(&[]), None);
        assert_eq!(parse_binary_plist_string(b"not a plist"), None);
        // Неверный магический заголовок.
        let mut object = vec![0x50];
        object.push(b'a');
        let mut wrong_magic = single_object_plist(&object);
        wrong_magic[0] = b'x';
        assert_eq!(parse_binary_plist_string(&wrong_magic), None);
        // Нестроковый объект (целое 0x10).
        assert_eq!(parse_binary_plist_string(&single_object_plist(&[0x10, 0x01])), None);
        // Расширенная длина не целым объектом.
        assert_eq!(parse_binary_plist_string(&single_object_plist(&[0x5F, 0x50, 0x01])), None);
        // 16-байтовое целое длины не поддерживается.
        assert_eq!(parse_binary_plist_string(&single_object_plist(&[0x5F, 0x14, 0, 0])), None);
        // Данные выходят за offset table.
        assert_eq!(parse_binary_plist_string(&single_object_plist(&[0x50 | 9, b'a'])), None);
        // Некорректный offsetIntSize.
        let mut bad_size = single_object_plist(&[0x50]);
        let len = bad_size.len();
        bad_size[len - 32 + 6] = 0;
        assert_eq!(parse_binary_plist_string(&bad_size), None);
        // Верхний объект за пределами таблицы.
        let mut bad_top = single_object_plist(&[0x50]);
        let len = bad_top.len();
        bad_top[len - 32 + 16..len - 32 + 24].copy_from_slice(&5_u64.to_be_bytes());
        assert_eq!(parse_binary_plist_string(&bad_top), None);
        // Смещение таблицы за пределами файла.
        let mut bad_table = single_object_plist(&[0x50]);
        let len = bad_table.len();
        bad_table[len - 32 + 24..len - 32 + 32].copy_from_slice(&9999_u64.to_be_bytes());
        assert_eq!(parse_binary_plist_string(&bad_table), None);
        // Смещение таблицы указывает на объект (object_offset >= offset_table_offset).
        let mut bytes = single_object_plist(&[0x50]);
        let len = bytes.len();
        bytes[len - 32 + 24..len - 32 + 32].copy_from_slice(&8_u64.to_be_bytes());
        assert_eq!(parse_binary_plist_string(&bytes), None);
        // numObjects == 0 и table за пределами файла.
        let mut empty_objects = single_object_plist(&[0x50]);
        let len = empty_objects.len();
        empty_objects[len - 32 + 8..len - 32 + 16].copy_from_slice(&0_u64.to_be_bytes());
        assert_eq!(parse_binary_plist_string(&empty_objects), None);
        // Заголовок без трейлера (меньше 40 байт).
        assert_eq!(parse_binary_plist_string(b"bplist00"), None);
        // Таблица смещений не помещается до трейлера.
        let mut over_table = single_object_plist(&[0x50]);
        let len = over_table.len();
        over_table[len - 32 + 8..len - 32 + 16].copy_from_slice(&2_u64.to_be_bytes());
        assert_eq!(parse_binary_plist_string(&over_table), None);
    }

    #[test]
    fn xattr__read_and_write__follow_java_contract() {
        let path = Path::new("/tmp/file.txt");
        let probe = MockProbe::default()
            .xattr(path, COMMENT_PROPERTY_NAME, b"value")
            .xattr(path, "empty", b"");
        assert_eq!(read_xattr(&probe, path, COMMENT_PROPERTY_NAME).as_deref(), Some(&b"value"[..]));
        assert_eq!(read_xattr(&probe, path, "empty"), None);
        assert_eq!(read_xattr(&probe, path, "missing"), None);
        assert!(write_xattr(&probe, path, TAGS_PROPERTY_NAME, b"tags"));
        assert_eq!(probe.xattr_value(path, TAGS_PROPERTY_NAME).as_deref(), Some(&b"tags"[..]));

        let failing = MockProbe::default().xattr_write_result(false);
        assert!(!write_xattr(&failing, path, TAGS_PROPERTY_NAME, b"tags"));
    }

    #[test]
    fn spotlight_comment__valid_invalid_and_missing__matches_contract() {
        let path = Path::new("/tmp/comment.txt");
        let valid = single_object_plist(&{
            let mut object = vec![0x50 | 5];
            object.extend_from_slice(b"hello");
            object
        });
        let probe = MockProbe::default().xattr(path, COMMENT_PROPERTY_NAME, &valid);
        assert_eq!(spotlight_comment(&probe, path).as_deref(), Some("hello"));

        let empty_value = MockProbe::default().xattr(path, COMMENT_PROPERTY_NAME, b"");
        assert_eq!(spotlight_comment(&empty_value, path), None);

        let missing = MockProbe::default();
        assert_eq!(spotlight_comment(&missing, path), None);

        let invalid = MockProbe::default().xattr(path, COMMENT_PROPERTY_NAME, b"not a plist");
        assert_eq!(spotlight_comment(&invalid, path), None);
    }

    #[test]
    fn set_comment_script_and_execute__escape_and_forward_to_osascript() {
        let script = set_comment_script("/tmp/a \"b\".txt", "say \"hi\" \\ bye");
        assert_eq!(
            script,
            "tell application \"Finder\" to set comment of file {posix file \"/tmp/a \\\"b\\\".txt\"} to \"say \\\"hi\\\" \\\\ bye\""
        );
        assert!(set_comment_script("/tmp/f", "c").contains("posix file \"/tmp/f\""));

        let probe = MockProbe::default()
            .apple_script(&set_comment_script("/tmp/f", "c"), Some(ScriptResult::ok("")));
        assert!(set_file_comment(&probe, "/tmp/f", "c"));
        assert_eq!(probe.apple_calls(), vec![(set_comment_script("/tmp/f", "c"), false)]);

        let failing = MockProbe::default()
            .apple_script(&set_comment_script("/tmp/f", "c"), Some(ScriptResult::failure("nope")));
        assert!(!set_file_comment(&failing, "/tmp/f", "c"));
    }
}
