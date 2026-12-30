//! Чтение и запись тем в XML (`ThemeReader`/`ThemeWriter` Java-оригинала).
//!
//! Формат совпадает с `ThemeXmlConstants`: корень `theme`, секции
//! `file_table`, `shell`, `editor`, `location_bar`, `status_bar`,
//! `quick_list`, цвета — в hex `RRGGBB`/`AARRGGBB` с необязательным
//! `alpha`, шрифты — `family`/`size`/`bold`/`italic`. Неизвестные элементы
//! игнорируются вместе с содержимым (как `unknownElement` в Java).

use std::io::Read;

use super::data::{ThemeColor, ThemeData, ThemeError, ThemeFont, colors, fonts};

/// Прочитать тему из XML-текста и записать явные значения в `template`.
///
/// # Errors
///
/// [`ThemeError::Parse`] при некорректном XML/атрибутах.
pub fn parse_theme_xml(input: &str, template: &mut ThemeData) -> Result<(), ThemeError> {
    let source = input.strip_prefix('\u{feff}').unwrap_or(input);
    let mut path: Vec<String> = Vec::new();
    let mut skip_depth: Option<usize> = None;
    let mut apply = |event: XmlEvent| -> Result<(), ThemeError> {
        match event {
            XmlEvent::Start { name, attributes } => {
                path.push(name.clone());
                if skip_depth.is_none() {
                    let parent: Vec<&str> =
                        path[..path.len() - 1].iter().map(String::as_str).collect();
                    if !is_structural(&parent, &name) {
                        if let Some(id) = font_target(&parent, &name) {
                            let font = create_font(&attributes)?;
                            template.set_font(id, font);
                        } else if let Some(id) = color_target(&parent, &name) {
                            if let Some(color) = create_color(&attributes)? {
                                template.set_color(id, Some(color));
                            }
                        } else {
                            skip_depth = Some(path.len());
                        }
                    }
                }
            }
            XmlEvent::End => {
                if skip_depth == Some(path.len()) {
                    skip_depth = None;
                }
                path.pop();
            }
        }
        Ok(())
    };
    parse_xml(source, &mut apply)
}

/// Прочитать тему из потока ввода.
///
/// # Errors
///
/// Ошибка ввода-вывода или [`ThemeError::Parse`].
pub fn read_theme<R: Read>(reader: &mut R, template: &mut ThemeData) -> Result<(), ThemeError> {
    let mut text = String::new();
    reader.read_to_string(&mut text)?;
    parse_theme_xml(&text, template)
}

/// Структурные элементы и допустимые родители (контекст из `ThemeReader`).
#[allow(clippy::unnested_or_patterns)]
fn is_structural(parent: &[&str], element: &str) -> bool {
    matches!(
        (parent, element),
        ([], "theme")
            | (
                ["theme"],
                "file_table" | "shell" | "editor" | "location_bar" | "status_bar" | "quick_list"
            )
            | (
                ["theme", "file_table"],
                "normal"
                    | "selected"
                    | "alternate"
                    | "unmatched"
                    | "hidden"
                    | "folder"
                    | "archive"
                    | "symlink"
                    | "read_only"
                    | "marked"
                    | "file"
            )
            | (
                [
                    "theme",
                    "file_table",
                    "hidden" | "folder" | "archive" | "symlink" | "read_only" | "marked" | "file"
                ],
                "normal" | "selected"
            )
            | (["theme", "shell" | "editor" | "location_bar"], "normal" | "selected")
            | (["theme", "quick_list"], "header" | "item")
            | (["theme", "quick_list", "item"], "normal" | "selected")
    )
}

/// Идентификатор шрифта для элемента `<font>` по родительскому контексту.
fn font_target(parent: &[&str], element: &str) -> Option<usize> {
    if element != "font" {
        return None;
    }
    match parent {
        ["theme", "file_table"] => Some(fonts::FILE_TABLE_FONT),
        ["theme", "shell"] => Some(fonts::TERMINAL_FONT),
        ["theme", "editor"] => Some(fonts::EDITOR_FONT),
        ["theme", "location_bar"] => Some(fonts::LOCATION_BAR_FONT),
        ["theme", "status_bar"] => Some(fonts::STATUS_BAR_FONT),
        ["theme", "quick_list", "header"] => Some(fonts::QUICK_LIST_HEADER_FONT),
        ["theme", "quick_list", "item"] => Some(fonts::QUICK_LIST_ITEM_FONT),
        _ => None,
    }
}

/// Идентификатор цвета для элемента-листа по пути его предков.
#[allow(clippy::too_many_lines, clippy::wildcard_imports)]
fn color_target(parent: &[&str], element: &str) -> Option<usize> {
    use colors::*;

    let id = match (parent, element) {
        (["theme", "file_table"], "border") => FILE_TABLE_BORDER_COLOR,
        (["theme", "file_table"], "inactive_border") => FILE_TABLE_INACTIVE_BORDER_COLOR,
        (["theme", "file_table"], "outline") => FILE_TABLE_SELECTED_OUTLINE_COLOR,
        (["theme", "file_table"], "inactive_outline") => FILE_TABLE_INACTIVE_SELECTED_OUTLINE_COLOR,

        (["theme", "file_table", "normal"], "background") => FILE_TABLE_BACKGROUND_COLOR,
        (["theme", "file_table", "normal"], "inactive_background") => {
            FILE_TABLE_INACTIVE_BACKGROUND_COLOR
        }
        (["theme", "file_table", "alternate"], "background") => {
            FILE_TABLE_ALTERNATE_BACKGROUND_COLOR
        }
        (["theme", "file_table", "alternate"], "inactive_background") => {
            FILE_TABLE_INACTIVE_ALTERNATE_BACKGROUND_COLOR
        }
        (["theme", "file_table", "selected"], "background") => FILE_TABLE_SELECTED_BACKGROUND_COLOR,
        (["theme", "file_table", "selected"], "inactive_background") => {
            FILE_TABLE_INACTIVE_SELECTED_BACKGROUND_COLOR
        }
        (["theme", "file_table", "selected"], "secondary_background") => {
            FILE_TABLE_SELECTED_SECONDARY_BACKGROUND_COLOR
        }
        (["theme", "file_table", "selected"], "inactive_secondary_background") => {
            FILE_TABLE_INACTIVE_SELECTED_SECONDARY_BACKGROUND_COLOR
        }
        (["theme", "file_table", "unmatched"], "background") => {
            FILE_TABLE_UNMATCHED_BACKGROUND_COLOR
        }
        (["theme", "file_table", "unmatched"], "foreground") => {
            FILE_TABLE_UNMATCHED_FOREGROUND_COLOR
        }

        (["theme", "file_table", "hidden", "normal"], "foreground") => HIDDEN_FILE_FOREGROUND_COLOR,
        (["theme", "file_table", "hidden", "normal"], "inactive_foreground") => {
            HIDDEN_FILE_INACTIVE_FOREGROUND_COLOR
        }
        (["theme", "file_table", "hidden", "selected"], "foreground") => {
            HIDDEN_FILE_SELECTED_FOREGROUND_COLOR
        }
        (["theme", "file_table", "hidden", "selected"], "inactive_foreground") => {
            HIDDEN_FILE_INACTIVE_SELECTED_FOREGROUND_COLOR
        }
        (["theme", "file_table", "folder", "normal"], "foreground") => FOLDER_FOREGROUND_COLOR,
        (["theme", "file_table", "folder", "normal"], "inactive_foreground") => {
            FOLDER_INACTIVE_FOREGROUND_COLOR
        }
        (["theme", "file_table", "folder", "selected"], "foreground") => {
            FOLDER_SELECTED_FOREGROUND_COLOR
        }
        (["theme", "file_table", "folder", "selected"], "inactive_foreground") => {
            FOLDER_INACTIVE_SELECTED_FOREGROUND_COLOR
        }
        (["theme", "file_table", "archive", "normal"], "foreground") => ARCHIVE_FOREGROUND_COLOR,
        (["theme", "file_table", "archive", "normal"], "inactive_foreground") => {
            ARCHIVE_INACTIVE_FOREGROUND_COLOR
        }
        (["theme", "file_table", "archive", "selected"], "foreground") => {
            ARCHIVE_SELECTED_FOREGROUND_COLOR
        }
        (["theme", "file_table", "archive", "selected"], "inactive_foreground") => {
            ARCHIVE_INACTIVE_SELECTED_FOREGROUND_COLOR
        }
        (["theme", "file_table", "symlink", "normal"], "foreground") => SYMLINK_FOREGROUND_COLOR,
        (["theme", "file_table", "symlink", "normal"], "inactive_foreground") => {
            SYMLINK_INACTIVE_FOREGROUND_COLOR
        }
        (["theme", "file_table", "symlink", "selected"], "foreground") => {
            SYMLINK_SELECTED_FOREGROUND_COLOR
        }
        (["theme", "file_table", "symlink", "selected"], "inactive_foreground") => {
            SYMLINK_INACTIVE_SELECTED_FOREGROUND_COLOR
        }
        (["theme", "file_table", "read_only", "normal"], "foreground") => {
            READ_ONLY_FOREGROUND_COLOR
        }
        (["theme", "file_table", "read_only", "normal"], "inactive_foreground") => {
            READ_ONLY_INACTIVE_FOREGROUND_COLOR
        }
        (["theme", "file_table", "read_only", "selected"], "foreground") => {
            READ_ONLY_SELECTED_FOREGROUND_COLOR
        }
        (["theme", "file_table", "read_only", "selected"], "inactive_foreground") => {
            READ_ONLY_INACTIVE_SELECTED_FOREGROUND_COLOR
        }
        (["theme", "file_table", "marked", "normal"], "foreground") => MARKED_FOREGROUND_COLOR,
        (["theme", "file_table", "marked", "normal"], "inactive_foreground") => {
            MARKED_INACTIVE_FOREGROUND_COLOR
        }
        (["theme", "file_table", "marked", "selected"], "foreground") => {
            MARKED_SELECTED_FOREGROUND_COLOR
        }
        (["theme", "file_table", "marked", "selected"], "inactive_foreground") => {
            MARKED_INACTIVE_SELECTED_FOREGROUND_COLOR
        }
        (["theme", "file_table", "file", "normal"], "foreground") => FILE_FOREGROUND_COLOR,
        (["theme", "file_table", "file", "normal"], "inactive_foreground") => {
            FILE_INACTIVE_FOREGROUND_COLOR
        }
        (["theme", "file_table", "file", "selected"], "foreground") => {
            FILE_SELECTED_FOREGROUND_COLOR
        }
        (["theme", "file_table", "file", "selected"], "inactive_foreground") => {
            FILE_INACTIVE_SELECTED_FOREGROUND_COLOR
        }

        (["theme", "shell", "normal"], "background") => TERMINAL_BACKGROUND_COLOR,
        (["theme", "shell", "normal"], "foreground") => TERMINAL_FOREGROUND_COLOR,
        (["theme", "shell", "selected"], "background") => TERMINAL_SELECTED_BACKGROUND_COLOR,
        (["theme", "shell", "selected"], "foreground") => TERMINAL_SELECTED_FOREGROUND_COLOR,

        (["theme", "editor", "normal"], "background") => EDITOR_BACKGROUND_COLOR,
        (["theme", "editor", "normal"], "foreground") => EDITOR_FOREGROUND_COLOR,
        (["theme", "editor", "selected"], "background") => EDITOR_SELECTED_BACKGROUND_COLOR,
        (["theme", "editor", "selected"], "foreground") => EDITOR_SELECTED_FOREGROUND_COLOR,

        (["theme", "location_bar"], "progress") => LOCATION_BAR_PROGRESS_COLOR,
        (["theme", "location_bar", "normal"], "background") => LOCATION_BAR_BACKGROUND_COLOR,
        (["theme", "location_bar", "normal"], "foreground") => LOCATION_BAR_FOREGROUND_COLOR,
        (["theme", "location_bar", "selected"], "background") => {
            LOCATION_BAR_SELECTED_BACKGROUND_COLOR
        }
        (["theme", "location_bar", "selected"], "foreground") => {
            LOCATION_BAR_SELECTED_FOREGROUND_COLOR
        }

        (["theme", "status_bar"], "background") => STATUS_BAR_BACKGROUND_COLOR,
        (["theme", "status_bar"], "foreground") => STATUS_BAR_FOREGROUND_COLOR,
        (["theme", "status_bar"], "border") => STATUS_BAR_BORDER_COLOR,
        (["theme", "status_bar"], "ok") => STATUS_BAR_OK_COLOR,
        (["theme", "status_bar"], "warning") => STATUS_BAR_WARNING_COLOR,
        (["theme", "status_bar"], "critical") => STATUS_BAR_CRITICAL_COLOR,

        (["theme", "quick_list", "header"], "foreground") => QUICK_LIST_HEADER_FOREGROUND_COLOR,
        (["theme", "quick_list", "header"], "background") => QUICK_LIST_HEADER_BACKGROUND_COLOR,
        (["theme", "quick_list", "header"], "secondary_background") => {
            QUICK_LIST_HEADER_SECONDARY_BACKGROUND_COLOR
        }
        (["theme", "quick_list", "item", "normal"], "foreground") => {
            QUICK_LIST_ITEM_FOREGROUND_COLOR
        }
        (["theme", "quick_list", "item", "normal"], "background") => {
            QUICK_LIST_ITEM_BACKGROUND_COLOR
        }
        (["theme", "quick_list", "item", "selected"], "foreground") => {
            QUICK_LIST_SELECTED_ITEM_FOREGROUND_COLOR
        }
        (["theme", "quick_list", "item", "selected"], "background") => {
            QUICK_LIST_SELECTED_ITEM_BACKGROUND_COLOR
        }
        _ => return None,
    };
    Some(id)
}

/// Атрибут по имени (без учёта регистра, как XML).
fn attribute<'a>(attributes: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attributes
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

/// Собрать цвет из атрибутов (`ThemeReader.createColor`).
fn create_color(attributes: &[(String, String)]) -> Result<Option<ThemeColor>, ThemeError> {
    let Some(color) = attribute(attributes, "color") else {
        return Ok(None);
    };
    ThemeColor::parse_hex(color, attribute(attributes, "alpha")).map(Some)
}

/// Собрать шрифт из атрибутов (`ThemeReader.createFont`).
fn create_font(attributes: &[(String, String)]) -> Result<Option<ThemeFont>, ThemeError> {
    let bold = attribute(attributes, "bold") == Some("true");
    let italic = attribute(attributes, "italic") == Some("true");
    let Some(size_text) = attribute(attributes, "size") else {
        return Ok(None);
    };
    let size: u16 = size_text
        .trim()
        .parse()
        .map_err(|_| ThemeError::Parse(format!("invalid font size: {size_text}")))?;
    let Some(family_text) = attribute(attributes, "family") else {
        return Ok(None);
    };
    let Ok(family) = resolve_family(family_text) else {
        return Ok(None);
    };
    Ok(Some(ThemeFont { family, size, bold, italic }))
}

/// Подобрать доступное семейство из списка `family1,family2,...`.
///
/// Доступны встроенные `Inter` (пропорциональный) и `Hack` (моноширинный);
/// синонимы типовых системных семейств отображаются на них, как Java
/// подбирает установленный шрифт. Если ничего не подошло — шрифт игнорируется.
fn resolve_family(families: &str) -> Result<String, ThemeError> {
    for token in families.split(',') {
        let name = token.trim().to_ascii_lowercase();
        if name.is_empty() {
            continue;
        }
        if name.contains("mono")
            || matches!(name.as_str(), "menlo" | "hack" | "courier" | "courier new")
        {
            return Ok("Hack".to_owned());
        }
        if matches!(
            name.as_str(),
            "inter"
                | "roboto"
                | "ubuntu"
                | "helvetica"
                | "helvetica neue"
                | "arial"
                | "dialog"
                | "sansserif"
                | "sans-serif"
                | "lucida grande"
                | "lucida sans"
                | "tahoma"
                | "geneva"
                | "verdana"
                | "sf pro"
                | "segoe ui"
        ) {
            return Ok("Inter".to_owned());
        }
    }
    Err(ThemeError::Parse(format!("no available font family: {families}")))
}

/// Записать тему в XML (`ThemeWriter.write`).
#[must_use]
pub fn write_theme_xml(data: &ThemeData) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<theme>\n");
    write_file_table(&mut out, data);
    write_shell(&mut out, data);
    write_editor(&mut out, data);
    write_location_bar(&mut out, data);
    write_status_bar(&mut out, data);
    write_quick_list(&mut out, data);
    out.push_str("</theme>\n");
    out
}

fn indent(out: &mut String, level: usize) {
    for _ in 0..level {
        out.push_str("    ");
    }
}

fn open(out: &mut String, level: usize, tag: &str) {
    indent(out, level);
    out.push('<');
    out.push_str(tag);
    out.push_str(">\n");
}

fn close(out: &mut String, level: usize, tag: &str) {
    indent(out, level);
    out.push_str("</");
    out.push_str(tag);
    out.push_str(">\n");
}

fn write_color(out: &mut String, level: usize, tag: &str, data: &ThemeData, id: usize) {
    let Some(color) = data.explicit_color(id) else {
        return;
    };
    indent(out, level);
    out.push('<');
    out.push_str(tag);
    out.push_str(" color=\"");
    out.push_str(&color.to_hex());
    out.push('"');
    if color.a != 255 {
        out.push_str(" alpha=\"");
        out.push_str(&color.alpha_hex());
        out.push('"');
    }
    out.push_str("/>\n");
}

fn write_font(out: &mut String, level: usize, tag: &str, data: &ThemeData, id: usize) {
    let Some(font) = data.explicit_font(id) else {
        return;
    };
    indent(out, level);
    out.push('<');
    out.push_str(tag);
    out.push_str(" family=\"");
    out.push_str(&escape_attribute(&font.family));
    out.push_str("\" size=\"");
    out.push_str(&font.size.to_string());
    out.push('"');
    if font.bold {
        out.push_str(" bold=\"true\"");
    }
    if font.italic {
        out.push_str(" italic=\"true\"");
    }
    out.push_str("/>\n");
}

fn escape_attribute(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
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

/// Секция `file_table` в порядке `ThemeWriter` (с сохранением особенностей
/// оригинала для `symlink`/`marked`/`read_only`).
#[allow(clippy::too_many_lines, clippy::wildcard_imports)]
fn write_file_table(out: &mut String, data: &ThemeData) {
    use colors::*;
    open(out, 1, "file_table");
    write_font(out, 2, "font", data, fonts::FILE_TABLE_FONT);
    write_color(out, 2, "border", data, FILE_TABLE_BORDER_COLOR);
    write_color(out, 2, "inactive_border", data, FILE_TABLE_INACTIVE_BORDER_COLOR);
    write_color(out, 2, "outline", data, FILE_TABLE_SELECTED_OUTLINE_COLOR);
    write_color(out, 2, "inactive_outline", data, FILE_TABLE_INACTIVE_SELECTED_OUTLINE_COLOR);

    open(out, 2, "normal");
    write_color(out, 3, "background", data, FILE_TABLE_BACKGROUND_COLOR);
    write_color(out, 3, "inactive_background", data, FILE_TABLE_INACTIVE_BACKGROUND_COLOR);
    close(out, 2, "normal");

    open(out, 2, "selected");
    write_color(out, 3, "background", data, FILE_TABLE_SELECTED_BACKGROUND_COLOR);
    write_color(out, 3, "inactive_background", data, FILE_TABLE_INACTIVE_SELECTED_BACKGROUND_COLOR);
    write_color(
        out,
        3,
        "inactive_secondary_background",
        data,
        FILE_TABLE_INACTIVE_SELECTED_SECONDARY_BACKGROUND_COLOR,
    );
    write_color(
        out,
        3,
        "secondary_background",
        data,
        FILE_TABLE_SELECTED_SECONDARY_BACKGROUND_COLOR,
    );
    close(out, 2, "selected");

    open(out, 2, "alternate");
    write_color(out, 3, "background", data, FILE_TABLE_ALTERNATE_BACKGROUND_COLOR);
    write_color(
        out,
        3,
        "inactive_background",
        data,
        FILE_TABLE_INACTIVE_ALTERNATE_BACKGROUND_COLOR,
    );
    close(out, 2, "alternate");

    open(out, 2, "unmatched");
    write_color(out, 3, "background", data, FILE_TABLE_UNMATCHED_BACKGROUND_COLOR);
    write_color(out, 3, "foreground", data, FILE_TABLE_UNMATCHED_FOREGROUND_COLOR);
    close(out, 2, "unmatched");

    write_category(
        out,
        data,
        "hidden",
        HIDDEN_FILE_FOREGROUND_COLOR,
        HIDDEN_FILE_INACTIVE_FOREGROUND_COLOR,
        HIDDEN_FILE_SELECTED_FOREGROUND_COLOR,
        HIDDEN_FILE_INACTIVE_SELECTED_FOREGROUND_COLOR,
    );
    write_category(
        out,
        data,
        "folder",
        FOLDER_FOREGROUND_COLOR,
        FOLDER_INACTIVE_FOREGROUND_COLOR,
        FOLDER_SELECTED_FOREGROUND_COLOR,
        FOLDER_INACTIVE_SELECTED_FOREGROUND_COLOR,
    );
    write_category(
        out,
        data,
        "archive",
        ARCHIVE_FOREGROUND_COLOR,
        ARCHIVE_INACTIVE_FOREGROUND_COLOR,
        ARCHIVE_SELECTED_FOREGROUND_COLOR,
        ARCHIVE_INACTIVE_SELECTED_FOREGROUND_COLOR,
    );
    write_category(
        out,
        data,
        "symlink",
        SYMLINK_FOREGROUND_COLOR,
        SYMLINK_INACTIVE_FOREGROUND_COLOR,
        SYMLINK_SELECTED_FOREGROUND_COLOR,
        SYMLINK_INACTIVE_SELECTED_FOREGROUND_COLOR,
    );
    write_category(
        out,
        data,
        "read_only",
        READ_ONLY_FOREGROUND_COLOR,
        READ_ONLY_INACTIVE_FOREGROUND_COLOR,
        READ_ONLY_SELECTED_FOREGROUND_COLOR,
        READ_ONLY_INACTIVE_SELECTED_FOREGROUND_COLOR,
    );
    write_category(
        out,
        data,
        "marked",
        MARKED_FOREGROUND_COLOR,
        MARKED_INACTIVE_FOREGROUND_COLOR,
        MARKED_SELECTED_FOREGROUND_COLOR,
        MARKED_INACTIVE_SELECTED_FOREGROUND_COLOR,
    );
    write_category(
        out,
        data,
        "file",
        FILE_FOREGROUND_COLOR,
        FILE_INACTIVE_FOREGROUND_COLOR,
        FILE_SELECTED_FOREGROUND_COLOR,
        FILE_INACTIVE_SELECTED_FOREGROUND_COLOR,
    );
    close(out, 1, "file_table");
}

#[allow(clippy::too_many_arguments)]
fn write_category(
    out: &mut String,
    data: &ThemeData,
    tag: &str,
    foreground: usize,
    inactive_foreground: usize,
    selected_foreground: usize,
    inactive_selected_foreground: usize,
) {
    open(out, 2, tag);
    open(out, 3, "normal");
    write_color(out, 4, "foreground", data, foreground);
    write_color(out, 4, "inactive_foreground", data, inactive_foreground);
    close(out, 3, "normal");
    open(out, 3, "selected");
    write_color(out, 4, "foreground", data, selected_foreground);
    write_color(out, 4, "inactive_foreground", data, inactive_selected_foreground);
    close(out, 3, "selected");
    close(out, 2, tag);
}

#[allow(clippy::wildcard_imports)]
fn write_shell(out: &mut String, data: &ThemeData) {
    use colors::*;
    open(out, 1, "shell");
    write_font(out, 2, "font", data, fonts::TERMINAL_FONT);
    open(out, 2, "normal");
    write_color(out, 3, "background", data, TERMINAL_BACKGROUND_COLOR);
    write_color(out, 3, "foreground", data, TERMINAL_FOREGROUND_COLOR);
    close(out, 2, "normal");
    open(out, 2, "selected");
    write_color(out, 3, "background", data, TERMINAL_SELECTED_BACKGROUND_COLOR);
    write_color(out, 3, "foreground", data, TERMINAL_SELECTED_FOREGROUND_COLOR);
    close(out, 2, "selected");
    close(out, 1, "shell");
}

#[allow(clippy::wildcard_imports)]
fn write_editor(out: &mut String, data: &ThemeData) {
    use colors::*;
    open(out, 1, "editor");
    write_font(out, 2, "font", data, fonts::EDITOR_FONT);
    open(out, 2, "normal");
    write_color(out, 3, "background", data, EDITOR_BACKGROUND_COLOR);
    write_color(out, 3, "foreground", data, EDITOR_FOREGROUND_COLOR);
    close(out, 2, "normal");
    open(out, 2, "selected");
    write_color(out, 3, "background", data, EDITOR_SELECTED_BACKGROUND_COLOR);
    write_color(out, 3, "foreground", data, EDITOR_SELECTED_FOREGROUND_COLOR);
    close(out, 2, "selected");
    close(out, 1, "editor");
}

#[allow(clippy::wildcard_imports)]
fn write_location_bar(out: &mut String, data: &ThemeData) {
    use colors::*;
    open(out, 1, "location_bar");
    write_font(out, 2, "font", data, fonts::LOCATION_BAR_FONT);
    write_color(out, 2, "progress", data, LOCATION_BAR_PROGRESS_COLOR);
    open(out, 2, "normal");
    write_color(out, 3, "background", data, LOCATION_BAR_BACKGROUND_COLOR);
    write_color(out, 3, "foreground", data, LOCATION_BAR_FOREGROUND_COLOR);
    close(out, 2, "normal");
    open(out, 2, "selected");
    write_color(out, 3, "background", data, LOCATION_BAR_SELECTED_BACKGROUND_COLOR);
    write_color(out, 3, "foreground", data, LOCATION_BAR_SELECTED_FOREGROUND_COLOR);
    close(out, 2, "selected");
    close(out, 1, "location_bar");
}

#[allow(clippy::wildcard_imports)]
fn write_status_bar(out: &mut String, data: &ThemeData) {
    use colors::*;
    open(out, 1, "status_bar");
    write_font(out, 2, "font", data, fonts::STATUS_BAR_FONT);
    write_color(out, 2, "background", data, STATUS_BAR_BACKGROUND_COLOR);
    write_color(out, 2, "foreground", data, STATUS_BAR_FOREGROUND_COLOR);
    write_color(out, 2, "border", data, STATUS_BAR_BORDER_COLOR);
    write_color(out, 2, "ok", data, STATUS_BAR_OK_COLOR);
    write_color(out, 2, "warning", data, STATUS_BAR_WARNING_COLOR);
    write_color(out, 2, "critical", data, STATUS_BAR_CRITICAL_COLOR);
    close(out, 1, "status_bar");
}

#[allow(clippy::wildcard_imports)]
fn write_quick_list(out: &mut String, data: &ThemeData) {
    use colors::*;
    open(out, 1, "quick_list");
    open(out, 2, "header");
    write_font(out, 3, "font", data, fonts::QUICK_LIST_HEADER_FONT);
    write_color(out, 3, "foreground", data, QUICK_LIST_HEADER_FOREGROUND_COLOR);
    write_color(out, 3, "background", data, QUICK_LIST_HEADER_BACKGROUND_COLOR);
    write_color(out, 3, "secondary_background", data, QUICK_LIST_HEADER_SECONDARY_BACKGROUND_COLOR);
    close(out, 2, "header");
    open(out, 2, "item");
    write_font(out, 3, "font", data, fonts::QUICK_LIST_ITEM_FONT);
    open(out, 3, "normal");
    write_color(out, 4, "foreground", data, QUICK_LIST_ITEM_FOREGROUND_COLOR);
    write_color(out, 4, "background", data, QUICK_LIST_ITEM_BACKGROUND_COLOR);
    close(out, 3, "normal");
    open(out, 3, "selected");
    write_color(out, 4, "foreground", data, QUICK_LIST_SELECTED_ITEM_FOREGROUND_COLOR);
    write_color(out, 4, "background", data, QUICK_LIST_SELECTED_ITEM_BACKGROUND_COLOR);
    close(out, 3, "selected");
    close(out, 2, "item");
    close(out, 1, "quick_list");
}

/// Событие минимального XML-парсера.
#[derive(Debug)]
enum XmlEvent {
    Start { name: String, attributes: Vec<(String, String)> },
    End,
}

fn xml_error(message: impl Into<String>) -> ThemeError {
    ThemeError::Parse(message.into())
}

fn parse_xml<F>(input: &str, on_event: &mut F) -> Result<(), ThemeError>
where
    F: FnMut(XmlEvent) -> Result<(), ThemeError>,
{
    let mut parser = Parser::new(input);
    parser.parse(on_event)
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
}

impl Parser {
    fn new(source: &str) -> Self {
        Self { chars: source.chars().collect(), pos: 0 }
    }

    fn parse<F>(&mut self, on_event: &mut F) -> Result<(), ThemeError>
    where
        F: FnMut(XmlEvent) -> Result<(), ThemeError>,
    {
        let mut stack: Vec<String> = Vec::new();
        while self.pos < self.chars.len() {
            if self.chars[self.pos] != '<' {
                self.pos += 1;
                continue;
            }
            self.pos += 1;
            let Some(ch) = self.chars.get(self.pos).copied() else {
                return Err(xml_error("unexpected end after '<'"));
            };
            match ch {
                '!' => self.parse_bang()?,
                '?' => {
                    self.pos += 1;
                    self.skip_until("?>", "processing instruction")?;
                }
                '/' => {
                    self.pos += 1;
                    let name = self.read_name("element")?;
                    self.skip_whitespace();
                    if self.chars.get(self.pos) != Some(&'>') {
                        return Err(xml_error(format!(
                            "expected '>' after closing tag '</{name}'"
                        )));
                    }
                    self.pos += 1;
                    let Some(open) = stack.pop() else {
                        return Err(xml_error(format!("unexpected closing tag '</{name}>'")));
                    };
                    if open != name {
                        return Err(xml_error(format!(
                            "mismatched closing tag '</{name}>', expected '</{open}>'"
                        )));
                    }
                    on_event(XmlEvent::End)?;
                }
                _ => {
                    let name = self.read_name("element")?;
                    let (attributes, self_closing) = self.parse_attributes(&name)?;
                    on_event(XmlEvent::Start { name: name.clone(), attributes })?;
                    if self_closing {
                        on_event(XmlEvent::End)?;
                    } else {
                        stack.push(name);
                    }
                }
            }
        }
        if let Some(name) = stack.pop() {
            return Err(xml_error(format!("unclosed element '<{name}>'")));
        }
        Ok(())
    }

    fn parse_bang(&mut self) -> Result<(), ThemeError> {
        self.pos += 1;
        if self.starts_with_at(self.pos, "--") {
            self.pos += 2;
            self.skip_until("-->", "comment")
        } else if self.starts_with_at(self.pos, "[CDATA[") {
            self.pos += 7;
            self.skip_until("]]>", "CDATA section")
        } else {
            self.skip_declaration()
        }
    }

    fn skip_declaration(&mut self) -> Result<(), ThemeError> {
        let mut quote: Option<char> = None;
        let mut brackets = 0_usize;
        while let Some(ch) = self.chars.get(self.pos).copied() {
            self.pos += 1;
            if let Some(open_quote) = quote {
                if ch == open_quote {
                    quote = None;
                }
                continue;
            }
            match ch {
                '"' | '\'' => quote = Some(ch),
                '[' => brackets += 1,
                ']' => brackets = brackets.saturating_sub(1),
                '>' if brackets == 0 => return Ok(()),
                _ => {}
            }
        }
        Err(xml_error("unterminated declaration"))
    }

    fn skip_until(&mut self, terminator: &str, kind: &str) -> Result<(), ThemeError> {
        while self.pos < self.chars.len() {
            if self.starts_with_at(self.pos, terminator) {
                self.pos += terminator.chars().count();
                return Ok(());
            }
            self.pos += 1;
        }
        Err(xml_error(format!("unterminated {kind}")))
    }

    fn starts_with_at(&self, pos: usize, pattern: &str) -> bool {
        pattern.chars().enumerate().all(|(offset, ch)| self.chars.get(pos + offset) == Some(&ch))
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.chars.get(self.pos), Some(' ' | '\t' | '\r' | '\n')) {
            self.pos += 1;
        }
    }

    fn read_name(&mut self, kind: &str) -> Result<String, ThemeError> {
        let mut name = String::new();
        while let Some(ch) = self.chars.get(self.pos).copied() {
            if ch.is_ascii_whitespace() || matches!(ch, '/' | '>' | '=' | '<') {
                break;
            }
            name.push(ch);
            self.pos += 1;
        }
        if name.is_empty() {
            return Err(xml_error(format!("expected {kind} name")));
        }
        Ok(name)
    }

    fn parse_attributes(
        &mut self,
        element: &str,
    ) -> Result<(Vec<(String, String)>, bool), ThemeError> {
        let mut attributes = Vec::new();
        loop {
            self.skip_whitespace();
            let Some(ch) = self.chars.get(self.pos).copied() else {
                return Err(xml_error(format!("unexpected end in tag '<{element}>'")));
            };
            match ch {
                '>' => {
                    self.pos += 1;
                    return Ok((attributes, false));
                }
                '/' => {
                    self.pos += 1;
                    if self.chars.get(self.pos) != Some(&'>') {
                        return Err(xml_error(format!(
                            "expected '>' after '/' in tag '<{element}>'"
                        )));
                    }
                    self.pos += 1;
                    return Ok((attributes, true));
                }
                _ => {
                    let attribute_name = self.read_name("attribute")?;
                    self.skip_whitespace();
                    if self.chars.get(self.pos) != Some(&'=') {
                        return Err(xml_error(format!(
                            "expected '=' after attribute '{attribute_name}'"
                        )));
                    }
                    self.pos += 1;
                    self.skip_whitespace();
                    let value = self.read_attribute_value()?;
                    if attributes.iter().any(|(existing, _)| existing == &attribute_name) {
                        return Err(xml_error(format!("duplicate attribute '{attribute_name}'")));
                    }
                    attributes.push((attribute_name, value));
                }
            }
        }
    }

    fn read_attribute_value(&mut self) -> Result<String, ThemeError> {
        let Some(quote) = self.chars.get(self.pos).copied().filter(|ch| *ch == '"' || *ch == '\'')
        else {
            return Err(xml_error("attribute value must be quoted"));
        };
        self.pos += 1;
        let mut raw = String::new();
        loop {
            let Some(ch) = self.chars.get(self.pos).copied() else {
                return Err(xml_error("unterminated attribute value"));
            };
            if ch == quote {
                self.pos += 1;
                break;
            }
            if ch == '<' {
                return Err(xml_error("'<' is not allowed in attribute value"));
            }
            raw.push(ch);
            self.pos += 1;
        }
        decode_entities(&raw)
    }
}

fn decode_entities(raw: &str) -> Result<String, ThemeError> {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(index) = rest.find('&') {
        out.push_str(&rest[..index]);
        let after = &rest[index + 1..];
        let Some(end) = after.find(';') else {
            return Err(xml_error("unterminated entity"));
        };
        out.push(decode_entity(&after[..end])?);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

fn decode_entity(entity: &str) -> Result<char, ThemeError> {
    match entity {
        "amp" => Ok('&'),
        "lt" => Ok('<'),
        "gt" => Ok('>'),
        "quot" => Ok('"'),
        "apos" => Ok('\''),
        _ => {
            let code = if let Some(hex) =
                entity.strip_prefix("#x").or_else(|| entity.strip_prefix("#X"))
            {
                u32::from_str_radix(hex, 16)
                    .map_err(|_| xml_error(format!("invalid character reference '&{entity};'")))?
            } else if let Some(decimal) = entity.strip_prefix('#') {
                decimal
                    .parse::<u32>()
                    .map_err(|_| xml_error(format!("invalid character reference '&{entity};'")))?
            } else {
                return Err(xml_error(format!("unknown entity '&{entity};'")));
            };
            let Some(ch) = char::from_u32(code) else {
                return Err(xml_error(format!("invalid character reference '&{entity};'")));
            };
            if ch == '\0' {
                return Err(xml_error(format!("invalid character reference '&{entity};'")));
            }
            Ok(ch)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_COLORS: &[(usize, &str)] = &[
        (colors::FILE_TABLE_BORDER_COLOR, "file_table/border"),
        (colors::FILE_TABLE_BACKGROUND_COLOR, "file_table/normal/background"),
        (colors::FILE_TABLE_ALTERNATE_BACKGROUND_COLOR, "file_table/alternate/background"),
        (colors::FILE_TABLE_INACTIVE_BACKGROUND_COLOR, "file_table/normal/inactive_background"),
        (
            colors::FILE_TABLE_INACTIVE_ALTERNATE_BACKGROUND_COLOR,
            "file_table/alternate/inactive_background",
        ),
        (colors::FILE_TABLE_UNMATCHED_BACKGROUND_COLOR, "file_table/unmatched/background"),
        (colors::FILE_TABLE_UNMATCHED_FOREGROUND_COLOR, "file_table/unmatched/foreground"),
        (colors::FILE_TABLE_SELECTED_BACKGROUND_COLOR, "file_table/selected/background"),
        (
            colors::FILE_TABLE_INACTIVE_SELECTED_BACKGROUND_COLOR,
            "file_table/selected/inactive_background",
        ),
        (colors::HIDDEN_FILE_FOREGROUND_COLOR, "file_table/hidden/normal/foreground"),
        (colors::FOLDER_FOREGROUND_COLOR, "file_table/folder/normal/foreground"),
        (colors::ARCHIVE_FOREGROUND_COLOR, "file_table/archive/normal/foreground"),
        (colors::SYMLINK_FOREGROUND_COLOR, "file_table/symlink/normal/foreground"),
        (colors::MARKED_FOREGROUND_COLOR, "file_table/marked/normal/foreground"),
        (colors::FILE_FOREGROUND_COLOR, "file_table/file/normal/foreground"),
        (colors::READ_ONLY_FOREGROUND_COLOR, "file_table/read_only/normal/foreground"),
        (colors::TERMINAL_FOREGROUND_COLOR, "shell/normal/foreground"),
        (colors::TERMINAL_BACKGROUND_COLOR, "shell/normal/background"),
        (colors::TERMINAL_SELECTED_FOREGROUND_COLOR, "shell/selected/foreground"),
        (colors::TERMINAL_SELECTED_BACKGROUND_COLOR, "shell/selected/background"),
        (colors::EDITOR_FOREGROUND_COLOR, "editor/normal/foreground"),
        (colors::EDITOR_BACKGROUND_COLOR, "editor/normal/background"),
        (colors::EDITOR_SELECTED_FOREGROUND_COLOR, "editor/selected/foreground"),
        (colors::EDITOR_SELECTED_BACKGROUND_COLOR, "editor/selected/background"),
        (colors::LOCATION_BAR_FOREGROUND_COLOR, "location_bar/normal/foreground"),
        (colors::LOCATION_BAR_BACKGROUND_COLOR, "location_bar/normal/background"),
        (colors::LOCATION_BAR_SELECTED_FOREGROUND_COLOR, "location_bar/selected/foreground"),
        (colors::LOCATION_BAR_SELECTED_BACKGROUND_COLOR, "location_bar/selected/background"),
        (colors::LOCATION_BAR_PROGRESS_COLOR, "location_bar/progress"),
        (colors::STATUS_BAR_FOREGROUND_COLOR, "status_bar/foreground"),
        (colors::STATUS_BAR_BACKGROUND_COLOR, "status_bar/background"),
        (colors::STATUS_BAR_BORDER_COLOR, "status_bar/border"),
        (colors::STATUS_BAR_OK_COLOR, "status_bar/ok"),
        (colors::STATUS_BAR_WARNING_COLOR, "status_bar/warning"),
        (colors::STATUS_BAR_CRITICAL_COLOR, "status_bar/critical"),
        (colors::QUICK_LIST_HEADER_BACKGROUND_COLOR, "quick_list/header/background"),
        (
            colors::QUICK_LIST_HEADER_SECONDARY_BACKGROUND_COLOR,
            "quick_list/header/secondary_background",
        ),
        (colors::QUICK_LIST_HEADER_FOREGROUND_COLOR, "quick_list/header/foreground"),
        (colors::QUICK_LIST_ITEM_BACKGROUND_COLOR, "quick_list/item/normal/background"),
        (colors::QUICK_LIST_ITEM_FOREGROUND_COLOR, "quick_list/item/normal/foreground"),
        (colors::QUICK_LIST_SELECTED_ITEM_BACKGROUND_COLOR, "quick_list/item/selected/background"),
        (colors::QUICK_LIST_SELECTED_ITEM_FOREGROUND_COLOR, "quick_list/item/selected/foreground"),
    ];

    #[test]
    fn parse_theme_xml__all_predefined_themes__parse() {
        for name in [
            "ClassicCommander",
            "Native",
            "RetroCommander",
            "Striped",
            "SolarizedDark",
            "SolarizedLight",
        ] {
            let xml = super::super::manager::predefined_theme_xml(name).expect("predefined xml");
            let mut data = ThemeData::new();
            parse_theme_xml(xml, &mut data).expect("predefined theme");
            if name == "Native" {
                assert!(data.is_font_set(fonts::TERMINAL_FONT), "{name} must set shell font");
            } else {
                assert!(
                    data.is_color_set(colors::FILE_TABLE_BACKGROUND_COLOR),
                    "{name} must set background"
                );
            }
        }
    }

    #[test]
    fn write_and_parse__roundtrip_preserves_values() {
        let mut data = ThemeData::new();
        data.set_color(colors::FILE_FOREGROUND_COLOR, Some(ThemeColor::rgba(1, 2, 3, 64)));
        data.set_color(colors::FOLDER_FOREGROUND_COLOR, Some(ThemeColor::rgb(0xAA, 0xBB, 0xCC)));
        data.set_font(
            fonts::FILE_TABLE_FONT,
            Some(ThemeFont { family: "Inter".to_owned(), size: 14, bold: true, italic: true }),
        );
        data.set_font(fonts::TERMINAL_FONT, Some(ThemeFont::monospace(12)));
        data.set_color(colors::STATUS_BAR_OK_COLOR, Some(ThemeColor::rgb(0x10, 0x20, 0x30)));
        data.set_color(
            colors::QUICK_LIST_SELECTED_ITEM_FOREGROUND_COLOR,
            Some(ThemeColor::rgb(9, 8, 7)),
        );
        let xml = write_theme_xml(&data);
        assert!(xml.contains("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<theme>\n"));
        assert!(xml.contains("<foreground color=\"010203\" alpha=\"40\"/>"));
        assert!(xml.contains("<font family=\"Inter\" size=\"14\" bold=\"true\" italic=\"true\"/>"));
        let mut parsed = ThemeData::new();
        parse_theme_xml(&xml, &mut parsed).expect("parse");
        assert_eq!(parsed, data);
    }

    #[test]
    fn parse_theme_xml__every_color_element__maps_to_id() {
        let color = ThemeColor::rgb(0x12, 0x34, 0x56);
        for (id, path) in ALL_COLORS {
            let parts: Vec<&str> = path.split('/').collect();
            let mut xml = String::from("<theme>");
            for part in &parts[..parts.len() - 1] {
                xml.push('<');
                xml.push_str(part);
                xml.push('>');
            }
            xml.push('<');
            xml.push_str(parts[parts.len() - 1]);
            xml.push_str(" color=\"");
            xml.push_str(&color.to_hex());
            xml.push_str("\"/>");
            for part in parts[..parts.len() - 1].iter().rev() {
                xml.push_str("</");
                xml.push_str(part);
                xml.push('>');
            }
            xml.push_str("</theme>");
            let mut data = ThemeData::new();
            parse_theme_xml(&xml, &mut data).expect("path color");
            assert_eq!(data.explicit_color(*id), Some(color), "{path}");
        }
    }

    #[test]
    fn parse_theme_xml__fonts_and_unknowns__handled() {
        let xml = r#"
            <theme>
              <file_table><font family="Inter,Arial" size="13" bold="true"/></file_table>
              <shell><font family="Menlo,Monospaced" size="11" italic="true"/></shell>
              <editor><font family="Unknown" size="9"/></editor>
              <location_bar><font family="Inter"/></location_bar>
              <status_bar><font size="12"/></status_bar>
              <quick_list>
                <header><font family="Inter" size="14"/></header>
                <item><font family="Hack" size="10"/></item>
              </quick_list>
              <font family="Inter" size="20"/>
              <unknown><font family="Inter" size="30"/><background color="ffffff"/></unknown>
              <file_table><normal><background color="ffffff"/><background/></normal></file_table>
            </theme>
        "#;
        let mut data = ThemeData::new();
        parse_theme_xml(xml, &mut data).expect("parse");
        let table = data.get_font(fonts::FILE_TABLE_FONT);
        assert_eq!((table.family.as_str(), table.size, table.bold), ("Inter", 13, true));
        let shell = data.get_font(fonts::TERMINAL_FONT);
        assert_eq!((shell.family.as_str(), shell.size, shell.italic), ("Hack", 11, true));
        assert!(!data.is_font_set(fonts::EDITOR_FONT));
        assert!(!data.is_font_set(fonts::LOCATION_BAR_FONT));
        assert!(!data.is_font_set(fonts::STATUS_BAR_FONT));
        assert_eq!(data.get_font(fonts::QUICK_LIST_HEADER_FONT).size, 14);
        assert_eq!(data.get_font(fonts::QUICK_LIST_ITEM_FONT).size, 10);
        assert_eq!(
            data.explicit_color(colors::FILE_TABLE_BACKGROUND_COLOR),
            Some(ThemeColor::WHITE)
        );
    }

    #[test]
    fn parse_theme_xml__malformed_and_errors__report() {
        let mut data = ThemeData::new();
        assert!(parse_theme_xml("<theme><file_table>", &mut data).is_err());
        assert!(parse_theme_xml("</theme>", &mut data).is_err());
        assert!(parse_theme_xml("<theme><x></theme>", &mut data).is_err());
        assert!(parse_theme_xml("<theme a=1/>", &mut data).is_err());
        assert!(parse_theme_xml("<theme a=\"1\" a=\"2\"/>", &mut data).is_err());
        assert!(parse_theme_xml("<theme>\u{0}<!DOCTYPE x [ <a> ]></theme>", &mut data).is_ok());
        assert!(parse_theme_xml("<theme><!-- c --><?pi?></theme>", &mut data).is_ok());
        assert!(parse_theme_xml("<theme><![CDATA[<x>]]></theme>", &mut data).is_ok());
        assert!(
            parse_theme_xml(
                "<theme><file_table><font family=\"Inter\" size=\"x\"/></file_table></theme>",
                &mut data
            )
            .is_err()
        );
        assert!(
            parse_theme_xml(
                "<theme><file_table><border color=\"zz\"/></file_table></theme>",
                &mut data
            )
            .is_err()
        );
        assert!(parse_theme_xml("<theme", &mut data).is_err());
        assert!(parse_theme_xml("<theme a=\"x", &mut data).is_err());
        assert!(parse_theme_xml("<theme><!-- x", &mut data).is_err());
        assert!(parse_theme_xml("<theme><!x", &mut data).is_err());
        assert!(parse_theme_xml("<theme a=\"&bad;\"/>", &mut data).is_err());
        assert!(parse_theme_xml("<theme a=\"&amp\"/>", &mut data).is_err());
        assert!(parse_theme_xml("<theme a=\"&#xZZ;\"/>", &mut data).is_err());
        assert!(parse_theme_xml("<theme a=\"&#0;\"/>", &mut data).is_err());
        assert!(parse_theme_xml("<theme a=\"&#x110000;\"/>", &mut data).is_err());
        assert!(parse_theme_xml("<theme a=\"<\"/>", &mut data).is_err());
        assert!(
            parse_theme_xml("<theme a='1' b=\"2\" c=\"&lt;&gt;&quot;&apos;&amp;\"/>", &mut data)
                .is_ok()
        );
        assert!(parse_theme_xml("<theme></x>", &mut data).is_err());
        assert!(parse_theme_xml("<", &mut data).is_err());
        assert!(parse_theme_xml("<theme a=\"1/>", &mut data).is_err());
        assert!(parse_theme_xml("<theme a/>", &mut data).is_err());
        assert!(parse_theme_xml("<theme /x>", &mut data).is_err());
        assert!(parse_theme_xml("<theme ></theme >", &mut data).is_ok());
        assert!(parse_theme_xml("<theme a=\"&#X41;&#65;&#x41;\"/>", &mut data).is_ok());
        assert!(parse_theme_xml("<theme a=\"&#x110000;\"/>", &mut data).is_err());
        assert!(parse_theme_xml("<theme a=\"&#999999999999999999999;\"/>", &mut data).is_err());
        assert!(parse_theme_xml("<theme a=\"&#x;\"/>", &mut data).is_err());
        assert!(parse_theme_xml("<theme><!DOCTYPE x \"q\" [ <a> ]></theme>", &mut data).is_ok());
        assert!(
            parse_theme_xml(
                "<theme><file_table><font family=\",,Inter\" size=\"12\"/></file_table></theme>",
                &mut data
            )
            .is_ok()
        );
        assert!(parse_theme_xml("<theme></theme", &mut data).is_err());
        assert!(parse_theme_xml("<theme><x></theme>", &mut data).is_err());
    }

    #[test]
    fn read_theme__stream__matches_parse() {
        let xml = b"<theme><file_table><normal><background color=\"000000\"/></normal></file_table></theme>";
        let mut data = ThemeData::new();
        read_theme(&mut &xml[..], &mut data).expect("read");
        assert_eq!(
            data.explicit_color(colors::FILE_TABLE_BACKGROUND_COLOR),
            Some(ThemeColor::BLACK)
        );
    }

    #[test]
    fn write_theme_xml__empty_and_full__stable() {
        let empty = write_theme_xml(&ThemeData::new());
        assert_eq!(empty.matches("<foreground").count(), 0);
        assert!(empty.contains("<file_table>\n        <normal>\n"));
        let mut data = ThemeData::new();
        data.set_font(fonts::EDITOR_FONT, Some(ThemeFont::proportional(12)));

        for id in 0..super::super::data::COLOR_COUNT {
            if (37..=40).contains(&id) {
                continue;
            }
            data.set_color(id, Some(ThemeColor::rgb(1, 2, 3)));
        }
        let xml = write_theme_xml(&data);
        let mut parsed = ThemeData::new();
        parse_theme_xml(&xml, &mut parsed).expect("roundtrip");
        assert_eq!(parsed, data);
        assert!(xml.contains("quick_list"), "quick list section present");
        assert!(xml.contains("<font family=\"Inter\" size=\"12\"/>"));
        assert_eq!(
            escape_attribute("A&B \"C\" 'D' <E>"),
            "A&amp;B &quot;C&quot; &apos;D&apos; &lt;E&gt;"
        );
    }
}
