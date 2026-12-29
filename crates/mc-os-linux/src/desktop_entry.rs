//! `.desktop`-файлы (freedesktop Desktop Entry Specification) — разбор,
//! поиск установленных приложений и подстановка полей `Exec`.
//!
//! В Java-оригинале отдельного парсера `.desktop` нет (в `os-linux` только
//! детекторы GNOME/KDE/Xfce и корзина). Модуль закрывает пункт `.desktop`
//! этапа 10.1 в упрощённом объёме:
//!
//! - разбор группы `[Desktop Entry]` (строки, комментарии, локализованные
//!   ключи игнорируются, списки через `;`, булевы `true`/`false`, escape
//!   `\s`, `\n`, `\t`, `\r`, `\\`);
//! - поиск `.desktop` в `$XDG_DATA_DIRS/*/applications` (первый каталог
//!   побеждает для одинакового desktop-id), фильтрация `Hidden`/`NoDisplay`
//!   и не-`Application`;
//! - подстановка полей `Exec`: `%f`/`%F`/`%u`/`%U` (один файл/URL),
//!   `%i` (`--icon`), `%c` (имя), `%%`; устаревшие поля удаляются. Как и в
//!   остальных местах порта, `%F`/`%U` поддерживают один аргумент.
//!
//! Не портировано: `TryExec` (доступность команды проверяет вызывающий),
//! `Actions`/локализованные `Name[xx]`, `Path` (рабочий каталог), `Terminal`,
//! рекурсивный обход подкаталогов `applications` (бэклог #79).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Разобранная запись `.desktop` (группа `[Desktop Entry]`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DesktopEntry {
    /// `Type` (`Application`/`Link`/`Directory`).
    pub entry_type: Option<String>,
    /// `Name` — отображаемое имя приложения.
    pub name: Option<String>,
    /// `GenericName` — обобщённое имя.
    pub generic_name: Option<String>,
    /// `Comment` — описание.
    pub comment: Option<String>,
    /// `Exec` — командная строка запуска с полями `%f` и т.п.
    pub exec: Option<String>,
    /// `TryExec` — команда проверки доступности.
    pub try_exec: Option<String>,
    /// `Icon` — имя/путь иконки.
    pub icon: Option<String>,
    /// `Path` — рабочий каталог приложения.
    pub path: Option<String>,
    /// `Terminal` — требуется ли терминал.
    pub terminal: bool,
    /// `NoDisplay` — скрыть из меню, но не считать удалённым.
    pub no_display: bool,
    /// `Hidden` — запись удалена.
    pub hidden: bool,
    /// `OnlyShowIn` — список DE, где показывать.
    pub only_show_in: Vec<String>,
    /// `NotShowIn` — список DE, где не показывать.
    pub not_show_in: Vec<String>,
    /// `MimeType` — список поддерживаемых MIME-типов.
    pub mime_types: Vec<String>,
    /// `Categories` — список категорий.
    pub categories: Vec<String>,
    /// `Actions` — список дополнительных действий.
    pub actions: Vec<String>,
}

/// Разобранное приложение из каталога `applications`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopApplication {
    /// Desktop-id (имя файла без `.desktop`).
    pub id: String,
    /// Путь к `.desktop`-файлу.
    pub path: PathBuf,
    /// Разобранная запись.
    pub entry: DesktopEntry,
}

impl DesktopEntry {
    /// Является ли запись приложением (`Type=Application` и непустой `Exec`).
    #[must_use]
    pub fn is_application(&self) -> bool {
        self.entry_type.as_deref() == Some("Application")
            && self.exec.as_deref().is_some_and(|exec| !exec.trim().is_empty())
    }

    /// Видима ли запись (`!Hidden && !NoDisplay`).
    #[must_use]
    pub const fn is_visible(&self) -> bool {
        !self.hidden && !self.no_display
    }

    /// Поддерживает ли приложение MIME-тип (без учёта регистра ASCII).
    #[must_use]
    pub fn supports_mime(&self, mime: &str) -> bool {
        self.mime_types.iter().any(|supported| supported.eq_ignore_ascii_case(mime))
    }

    /// Команда запуска приложения (`Exec` после подстановки полей).
    ///
    /// `target` подставляется вместо `%f`/`%F`/`%u`/`%U` (в упрощённом
    /// порте поддерживается один файл/URL). Возвращает `None`, если `Exec`
    /// нет или после подстановки не осталось аргументов.
    #[must_use]
    pub fn exec_tokens(&self, target: Option<&Path>) -> Option<Vec<String>> {
        let exec = self.exec.as_deref()?;
        expand_exec(exec, target, self.icon.as_deref(), self.name.as_deref())
    }
}

/// Разбирает текст `.desktop`-файла; читается только группа
/// `[Desktop Entry]`.
#[must_use]
pub fn parse_desktop_entry(text: &str) -> DesktopEntry {
    let mut entry = DesktopEntry::default();
    let mut in_main_group = false;
    for raw_line in text.lines() {
        let line = raw_line.trim_start_matches('\u{feff}').trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_main_group = &line[1..line.len() - 1] == "Desktop Entry";
            continue;
        }
        if !in_main_group {
            continue;
        }
        let Some((raw_key, raw_value)) = line.split_once('=') else {
            continue;
        };
        let key = raw_key.trim();
        if key.is_empty() || key.contains('[') {
            continue;
        }
        let value = unescape(raw_value.trim());
        match key {
            "Type" => entry.entry_type = Some(value),
            "Name" => entry.name = Some(value),
            "GenericName" => entry.generic_name = Some(value),
            "Comment" => entry.comment = Some(value),
            "Exec" => entry.exec = Some(value),
            "TryExec" => entry.try_exec = Some(value),
            "Icon" => entry.icon = Some(value),
            "Path" => entry.path = Some(value),
            "Terminal" => entry.terminal = value == "true",
            "NoDisplay" => entry.no_display = value == "true",
            "Hidden" => entry.hidden = value == "true",
            "OnlyShowIn" => entry.only_show_in = split_list(&value),
            "NotShowIn" => entry.not_show_in = split_list(&value),
            "MimeType" => entry.mime_types = split_list(&value),
            "Categories" => entry.categories = split_list(&value),
            "Actions" => entry.actions = split_list(&value),
            _ => {}
        }
    }
    entry
}

fn split_list(value: &str) -> Vec<String> {
    value.split(';').map(str::trim).filter(|item| !item.is_empty()).map(str::to_owned).collect()
}

fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') | None => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
        }
    }
    out
}

fn expand_exec(
    exec: &str,
    target: Option<&Path>,
    icon: Option<&str>,
    name: Option<&str>,
) -> Option<Vec<String>> {
    let args = split_exec(exec);
    let mut expanded = Vec::with_capacity(args.len());
    for arg in args {
        if arg == "%i" {
            if let Some(icon) = icon.filter(|icon| !icon.is_empty()) {
                expanded.push("--icon".to_owned());
                expanded.push(icon.to_owned());
            }
            continue;
        }
        let mut out = String::with_capacity(arg.len());
        let mut chars = arg.chars();
        while let Some(ch) = chars.next() {
            if ch != '%' {
                out.push(ch);
                continue;
            }
            let Some(code) = chars.next() else {
                out.push('%');
                break;
            };
            match code {
                '%' => out.push('%'),
                'f' | 'F' | 'u' | 'U' => {
                    if let Some(target) = target {
                        out.push_str(&target.to_string_lossy());
                    }
                }
                'i' => {
                    if let Some(icon) = icon {
                        out.push_str(icon);
                    }
                }
                'c' => {
                    if let Some(name) = name {
                        out.push_str(name);
                    }
                }
                'k' | 'd' | 'D' | 'n' | 'N' | 'v' | 'm' => {}
                other => {
                    out.push('%');
                    out.push(other);
                }
            }
        }
        if !out.is_empty() {
            expanded.push(out);
        }
    }
    if expanded.is_empty() { None } else { Some(expanded) }
}

fn split_exec(exec: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut has_token = false;
    let mut in_quotes = false;
    let mut chars = exec.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                in_quotes = !in_quotes;
                has_token = true;
            }
            '\\' => {
                if let Some(next) = chars.next() {
                    current.push(next);
                    has_token = true;
                }
            }
            ch if ch.is_whitespace() && !in_quotes => {
                if has_token {
                    args.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            ch => {
                current.push(ch);
                has_token = true;
            }
        }
    }
    if has_token {
        args.push(current);
    }
    args
}

/// Читает и разбирает `.desktop`-файл.
///
/// # Errors
///
/// Ошибка ввода-вывода при чтении файла.
pub fn read_desktop_entry(path: &Path) -> io::Result<DesktopEntry> {
    let text = fs::read_to_string(path)?;
    Ok(parse_desktop_entry(&text))
}

/// Находит видимые приложения в `<dir>/applications/*.desktop` для каждого
/// каталога данных из `data_dirs` (в порядке приоритета).
///
/// Ошибки чтения каталогов и отдельных файлов пропускаются; повторяющиеся
/// desktop-id из более приоритетного каталога побеждают.
#[must_use]
pub fn discover_applications(data_dirs: &[PathBuf]) -> Vec<DesktopApplication> {
    let mut seen = std::collections::BTreeSet::new();
    let mut apps = Vec::new();
    for data_dir in data_dirs {
        let apps_dir = data_dir.join("applications");
        let Ok(read_dir) = fs::read_dir(&apps_dir) else {
            continue;
        };
        let mut candidates: Vec<PathBuf> = read_dir
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "desktop"))
            .collect();
        candidates.sort();
        for path in candidates {
            let Some(id) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            if !seen.insert(id.to_owned()) {
                continue;
            }
            let Ok(entry) = read_desktop_entry(&path) else {
                continue;
            };
            if !entry.is_visible() || !entry.is_application() {
                continue;
            }
            apps.push(DesktopApplication { id: id.to_owned(), path, entry });
        }
    }
    apps
}

/// Приложения, поддерживающие MIME-тип `mime` (в порядке обнаружения).
#[must_use]
pub fn applications_for_mime<'a>(
    apps: &'a [DesktopApplication],
    mime: &str,
) -> Vec<&'a DesktopApplication> {
    apps.iter().filter(|app| app.entry.supports_mime(mime)).collect()
}

#[cfg(test)]
mod tests {
    use mc_testkit::TempDir;

    use super::*;

    #[test]
    fn parse_desktop_entry__full_entry__parses_and_ignores_other_groups_and_locales() {
        let text = "\u{feff}# comment\n[Desktop Entry]\n\
                    Type=Application\nName=Editor\\sPro\nName[de]=Editor\n\
                    GenericName=Text Editor\nComment=Edit\\nfiles\\tnow\\r\\x\\\\\n\
                    Exec=editor --name=%c %U\nTryExec=editor\nIcon=edit\n\
                    Path=/work\nTerminal=true\nNoDisplay=false\nHidden=false\n\
                    OnlyShowIn=GNOME;KDE;\nNotShowIn=Xfce;\n\
                    MimeType=text/plain;text/markdown;;\nCategories=Utility;TextEditor;\n\
                    Actions=new;open;\nUnknown=value\nmalformed line\n\
                    [Desktop Action new]\nName=New\nExec=editor --new\n";
        let entry = parse_desktop_entry(text);
        assert_eq!(entry.entry_type.as_deref(), Some("Application"));
        assert_eq!(entry.name.as_deref(), Some("Editor Pro"));
        assert_eq!(entry.generic_name.as_deref(), Some("Text Editor"));
        assert_eq!(entry.comment.as_deref(), Some("Edit\nfiles\tnow\r\\x\\"));
        assert_eq!(entry.exec.as_deref(), Some("editor --name=%c %U"));
        assert_eq!(entry.try_exec.as_deref(), Some("editor"));
        assert_eq!(entry.icon.as_deref(), Some("edit"));
        assert_eq!(entry.path.as_deref(), Some("/work"));
        assert!(entry.terminal);
        assert!(!entry.no_display);
        assert!(!entry.hidden);
        assert_eq!(entry.only_show_in, ["GNOME", "KDE"]);
        assert_eq!(entry.not_show_in, ["Xfce"]);
        assert_eq!(entry.mime_types, ["text/plain", "text/markdown"]);
        assert_eq!(entry.categories, ["Utility", "TextEditor"]);
        assert_eq!(entry.actions, ["new", "open"]);
        assert!(entry.is_application());
        assert!(entry.is_visible());
        assert!(entry.supports_mime("TEXT/PLAIN"));
        assert!(!entry.supports_mime("image/png"));
    }

    #[test]
    fn parse_desktop_entry__flags_and_empty_text__defaults() {
        let entry =
            parse_desktop_entry("[Desktop Entry]\nType=Link\nHidden=true\nNoDisplay=true\n");
        assert!(!entry.is_application());
        assert!(!entry.is_visible());
        assert!(entry.hidden && entry.no_display);
        let default = DesktopEntry::default();
        assert_eq!(default, parse_desktop_entry(""));
        assert_eq!(default.exec_tokens(Some(Path::new("/tmp/f"))), None);
        let escape_only = parse_desktop_entry("[Desktop Entry]\nComment=tail\\\nExec=a\\q\n");
        assert_eq!(escape_only.comment.as_deref(), Some("tail\\"));
        assert_eq!(escape_only.exec.as_deref(), Some("a\\q"));
    }

    #[test]
    fn exec_tokens__field_codes__expanded() {
        let entry = parse_desktop_entry(
            "[Desktop Entry]\nType=Application\nName=My App\nIcon=app-icon\n\
             Exec=app \"--title=%c\" %i %f %% %k %x %u\n",
        );
        let tokens = entry.exec_tokens(Some(Path::new("/tmp/a b.txt"))).expect("tokens");
        assert_eq!(
            tokens,
            vec![
                "app",
                "--title=My App",
                "--icon",
                "app-icon",
                "/tmp/a b.txt",
                "%",
                "%x",
                "/tmp/a b.txt"
            ]
        );
        let no_target = entry.exec_tokens(None).expect("tokens");
        assert_eq!(no_target, vec!["app", "--title=My App", "--icon", "app-icon", "%", "%x"]);
        let quiet = parse_desktop_entry("[Desktop Entry]\nType=Application\nExec=tool %i %f\n");
        assert_eq!(quiet.exec_tokens(None).expect("tokens"), vec!["tool"]);
    }

    #[test]
    fn exec_tokens__embedded_field_codes_and_empty_result__handled() {
        let entry = parse_desktop_entry("[Desktop Entry]\nType=Application\nExec=cmd x%fy\n");
        assert_eq!(entry.exec_tokens(Some(Path::new("/f"))).expect("tokens"), vec!["cmd", "x/fy"]);
        let only_field = parse_desktop_entry("[Desktop Entry]\nType=Application\nExec=%f\n");
        assert_eq!(only_field.exec_tokens(None), None);
        assert_eq!(only_field.exec_tokens(Some(Path::new("/f"))), Some(vec!["/f".to_owned()]));
        let trailing_percent =
            parse_desktop_entry("[Desktop Entry]\nType=Application\nExec=cmd %\n");
        assert_eq!(
            trailing_percent.exec_tokens(None),
            Some(vec!["cmd".to_owned(), "%".to_owned()])
        );
        let quoted_escape =
            parse_desktop_entry("[Desktop Entry]\nType=Application\nExec=cmd \"a b\\\"c\" d\n");
        assert_eq!(quoted_escape.exec_tokens(None).expect("tokens"), vec!["cmd", "a b\"c", "d"]);
        let empty_quotes = parse_desktop_entry("[Desktop Entry]\nType=Application\nExec=\"\"\n");
        assert_eq!(empty_quotes.exec_tokens(None), None);
        let trailing_backslash =
            parse_desktop_entry("[Desktop Entry]\nType=Application\nExec=cmd \\\n");
        assert_eq!(trailing_backslash.exec_tokens(None), Some(vec!["cmd".to_owned()]));
    }

    #[test]
    fn read_desktop_entry__file_and_missing__parses_or_errors() {
        let dir = TempDir::new("os-linux-desktop-entry").expect("temp dir");
        let file = dir.path().join("app.desktop");
        fs::write(&file, "[Desktop Entry]\nType=Application\nName=App\nExec=app %f\n")
            .expect("write");
        let entry = read_desktop_entry(&file).expect("read");
        assert_eq!(entry.name.as_deref(), Some("App"));
        assert!(read_desktop_entry(&dir.path().join("missing.desktop")).is_err());
    }

    #[test]
    fn discover_applications__data_dirs_precedence_and_filters__returns_visible_apps() {
        let dir = TempDir::new("os-linux-apps").expect("temp dir");
        let first = dir.path().join("first");
        let second = dir.path().join("second");
        for base in [&first, &second] {
            fs::create_dir_all(base.join("applications")).expect("mkdir apps");
        }
        let write = |path: &Path, text: &str| {
            fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            fs::write(path, text).expect("write");
        };
        write(
            &first.join("applications/app.desktop"),
            "[Desktop Entry]\nType=Application\nName=First\nExec=first\n",
        );
        write(
            &second.join("applications/app.desktop"),
            "[Desktop Entry]\nType=Application\nName=Second\nExec=second\n",
        );
        write(
            &first.join("applications/dup.desktop"),
            "[Desktop Entry]\nType=Application\nName=Hidden\nHidden=true\nExec=h\n",
        );
        write(
            &second.join("applications/dup.desktop"),
            "[Desktop Entry]\nType=Application\nName=Visible\nExec=v\n",
        );
        write(
            &first.join("applications/nodisplay.desktop"),
            "[Desktop Entry]\nType=Application\nName=No\nNoDisplay=true\nExec=n\n",
        );
        write(
            &first.join("applications/link.desktop"),
            "[Desktop Entry]\nType=Link\nName=Link\nExec=x\n",
        );
        write(
            &first.join("applications/bad.desktop"),
            "[Desktop Entry]\nType=Application\nName=Bad\n",
        );
        write(&first.join("applications/readme.txt"), "not desktop");
        fs::write(first.join("applications/binary.desktop"), [0xff_u8, 0xfe]).expect("write");
        let apps =
            discover_applications(&[first.clone(), second.clone(), dir.path().join("missing")]);
        let ids: Vec<&str> = apps.iter().map(|app| app.id.as_str()).collect();
        assert_eq!(ids, ["app"]);
        assert_eq!(apps[0].entry.name.as_deref(), Some("First"));
        assert_eq!(apps[0].path, first.join("applications/app.desktop"));

        // Если первый каталог содержал скрытый dup.desktop, второй с тем же
        // id не подхватывается (дедупликация по desktop-id).
        let dir2 = TempDir::new("os-linux-apps2").expect("temp dir");
        fs::create_dir_all(dir2.path().join("applications")).expect("mkdir apps");
        fs::write(
            dir2.path().join("applications/dup.desktop"),
            "[Desktop Entry]\nType=Application\nName=Hidden\nHidden=true\nExec=h\n",
        )
        .expect("write");
        let apps = discover_applications(&[dir2.path().to_path_buf(), second]);
        let ids: Vec<&str> = apps.iter().map(|app| app.id.as_str()).collect();
        assert_eq!(ids, ["app"]);
        assert_eq!(apps[0].entry.name.as_deref(), Some("Second"));
    }

    #[test]
    fn applications_for_mime__filters_by_mime__returns_matches() {
        let app = |id: &str, mimes: &str| DesktopApplication {
            id: id.to_owned(),
            path: PathBuf::from(format!("/apps/{id}.desktop")),
            entry: DesktopEntry {
                entry_type: Some("Application".to_owned()),
                exec: Some("app".to_owned()),
                mime_types: split_list(mimes),
                ..DesktopEntry::default()
            },
        };
        let apps = vec![app("a", "text/plain;"), app("b", "image/png;"), app("c", "")];
        let found = applications_for_mime(&apps, "text/plain");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "a");
        assert_eq!(applications_for_mime(&apps, "video/mp4").len(), 0);
        let _ = split_list(";a;;b;");
        let _ = unescape("plain");
    }
}
