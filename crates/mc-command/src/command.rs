//! Команда и её разбор (`Command`, `CommandType` Java-оригинала).
//!
//! Команда состоит из alias, строки команды, типа (`NORMAL_COMMAND`,
//! `SYSTEM_COMMAND`, `INVISIBLE_COMMAND`) и необязательного отображаемого
//! имени. Строка команды разбирается на токены с кавычками/экранированием и
//! подстановкой ключевых слов:
//!
//! - `$f` — абсолютный путь файла (`getAbsolutePath`);
//! - `$n` — имя файла (`getName`);
//! - `$e` — расширение без точки (`getExtension`, пусто если нет);
//! - `$b` — имя без расширения (`getNameWithoutExtension`);
//! - `$p` — абсолютный путь родителя (`getParent`, пусто для корня);
//! - `$j` — текущий каталог (`user.dir` в Java; в порте передаётся явно).
//!
//! Отличия от Java-оригинала:
//!
//! - Swing-иконка (`Icon`) не хранится — GUI-фаза 11 добавит своё
//!   представление; конструкторы заменены [`Command::new`] +
//!   [`Command::with_type`]/[`Command::with_display_name`];
//! - `$j` не читает `System.getProperty("user.dir")`, а принимает `cwd`
//!   параметром (чистая функция);
//! - пустой срез файлов не приводит к `ArrayIndexOutOfBoundsException`:
//!   `$j` подставляется, остальные ключевые слова остаются как есть;
//! - `hashCode` Java зависел от identity-хеша enum и не воспроизводится;
//!   `Hash` в Rust согласован с `PartialEq`;
//! - `compareTo` реализован методом [`Command::compare_java`], а не трейтом
//!   `Ord`: порядок Java игнорирует тип команды, что нарушило бы контракт
//!   `Ord` (`a == b iff cmp == Equal`).

use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};

use mc_vfs::{FileHandle, java_string_compare};

/// Тип команды (`CommandType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CommandType {
    /// Обычная видимая и изменяемая команда (`NORMAL_COMMAND`).
    Normal,
    /// Системная невидимая и неизменяемая команда (`SYSTEM_COMMAND`).
    System,
    /// Невидимая, но изменяемая команда (`INVISIBLE_COMMAND`).
    Invisible,
}

impl CommandType {
    /// Разбирает значение атрибута `type` в `commands.xml`
    /// (`CommandType.parseCommandType`): `system`/`invisible`, иначе
    /// `Normal` (включая `None`).
    #[must_use]
    pub fn parse_xml(value: Option<&str>) -> Self {
        match value {
            Some("system") => Self::System,
            Some("invisible") => Self::Invisible,
            _ => Self::Normal,
        }
    }

    /// Значение атрибута `type` для XML (`toString` Java: `None` у `Normal`).
    #[must_use]
    pub const fn xml_value(self) -> Option<&'static str> {
        match self {
            Self::Normal => None,
            Self::System => Some("system"),
            Self::Invisible => Some("invisible"),
        }
    }

    /// Имя константы для `commands.yaml` (`NORMAL_COMMAND`, …).
    #[must_use]
    pub const fn yaml_name(self) -> &'static str {
        match self {
            Self::Normal => "NORMAL_COMMAND",
            Self::System => "SYSTEM_COMMAND",
            Self::Invisible => "INVISIBLE_COMMAND",
        }
    }

    /// Разбирает имя константы из `commands.yaml` (`None` для неизвестного).
    #[must_use]
    pub fn from_yaml_name(name: &str) -> Option<Self> {
        match name {
            "NORMAL_COMMAND" => Some(Self::Normal),
            "SYSTEM_COMMAND" => Some(Self::System),
            "INVISIBLE_COMMAND" => Some(Self::Invisible),
            _ => None,
        }
    }
}

/// Скомпилированное описание команды (`Command`).
#[derive(Debug, Clone)]
pub struct Command {
    alias: String,
    value: String,
    display_name: Option<String>,
    kind: CommandType,
}

impl Command {
    /// Создаёт обычную команду без отображаемого имени
    /// (`new Command(alias, command)`).
    #[must_use]
    pub fn new(alias: impl Into<String>, command: impl Into<String>) -> Self {
        Self {
            alias: alias.into(),
            value: command.into(),
            display_name: None,
            kind: CommandType::Normal,
        }
    }

    /// Создаёт команду с типом (`new Command(alias, command, type)`).
    #[must_use]
    pub fn with_type(
        alias: impl Into<String>,
        command: impl Into<String>,
        command_type: CommandType,
    ) -> Self {
        Self { alias: alias.into(), value: command.into(), display_name: None, kind: command_type }
    }

    /// Задаёт тип команды.
    #[must_use]
    pub const fn set_type(mut self, command_type: CommandType) -> Self {
        self.kind = command_type;
        self
    }

    /// Задаёт отображаемое имя (`new Command(alias, command, type, displayName)`).
    #[must_use]
    pub fn with_display_name(mut self, display_name: impl Into<String>) -> Self {
        self.display_name = Some(display_name.into());
        self
    }

    /// Alias команды (`getAlias`).
    #[must_use]
    pub fn alias(&self) -> &str {
        &self.alias
    }

    /// Исходная строка команды (`getCommand`).
    #[must_use]
    pub fn command(&self) -> &str {
        &self.value
    }

    /// Тип команды (`getType`).
    #[must_use]
    pub const fn command_type(&self) -> CommandType {
        self.kind
    }

    /// Отображаемое имя (`getDisplayName`): alias, если не задано.
    #[must_use]
    pub fn display_name(&self) -> &str {
        self.display_name.as_deref().unwrap_or(&self.alias)
    }

    /// Задано ли отображаемое имя (`isDisplayNameSet`).
    #[must_use]
    pub const fn is_display_name_set(&self) -> bool {
        self.display_name.is_some()
    }

    /// Сравнение в порядке `Command.compareTo`: отображаемое имя, alias,
    /// строка команды (порядок Java `String.compareTo`).
    #[must_use]
    pub fn compare_java(&self, other: &Self) -> Ordering {
        java_string_compare(self.display_name(), other.display_name())
            .then_with(|| java_string_compare(&self.alias, &other.alias))
            .then_with(|| java_string_compare(&self.value, &other.value))
    }

    /// Возвращает токены команды без подстановки ключевых слов
    /// (`getTokens()`).
    #[must_use]
    pub fn tokens(&self) -> Vec<String> {
        Self::tokenize(&self.value, None, "")
    }

    /// Возвращает токены с подстановкой значений одного файла
    /// (`getTokens(AbstractFile)`).
    #[must_use]
    pub fn tokens_for_file(&self, file: &FileHandle, cwd: &str) -> Vec<String> {
        Self::tokenize(&self.value, Some(std::slice::from_ref(file)), cwd)
    }

    /// Возвращает токены с подстановкой значений набора файлов
    /// (`getTokens(AbstractFile[])`/`getTokens(FileSet)`).
    #[must_use]
    pub fn tokens_for_files(&self, files: &[FileHandle], cwd: &str) -> Vec<String> {
        Self::tokenize(&self.value, Some(files), cwd)
    }

    /// Содержит ли команда ключевые слова выбранного файла
    /// (`hasSelectedFileKeyword`): `$f`, `$n`, `$e`, `$b`, `$p` в начале
    /// любого токена без подстановки (как в Java).
    #[must_use]
    pub fn has_selected_file_keyword(&self) -> bool {
        const PREFIXES: [&str; 5] = ["$f", "$n", "$e", "$b", "$p"];
        self.tokens().iter().any(|token| PREFIXES.iter().any(|prefix| token.starts_with(prefix)))
    }

    /// Разбирает строку команды на токены (порт `getTokens(String, AbstractFile[])`).
    ///
    /// `files == None` — без подстановки ключевых слов (поведение
    /// `getTokens(String)`); `files == Some(&[])` — `$j` подставляется,
    /// остальные ключевые слова остаются литералами; непустой срез —
    /// подстановка по правилам Java (в кавычках файлы разделяются пробелом,
    /// вне кавычек — отдельными токенами). `cwd` используется для `$j`.
    #[must_use]
    pub fn tokenize(command: &str, files: Option<&[FileHandle]>, cwd: &str) -> Vec<String> {
        let trimmed = java_trim(command);
        let chars: Vec<char> = trimmed.chars().collect();
        let length = chars.len();
        let mut tokens: Vec<String> = Vec::new();
        let mut current = String::new();
        let mut in_quotes = false;
        let mut index = 0;

        while index < length {
            let ch = chars[index];
            if ch == '"' {
                current.push(ch);
                in_quotes = !in_quotes;
            } else if ch == '\\' {
                if index + 1 != length {
                    index += 1;
                    current.push(chars[index]);
                }
            } else if ch == ' ' && !in_quotes {
                while index + 1 < length && chars[index + 1] == ' ' {
                    index += 1;
                }
                tokens.push(std::mem::take(&mut current));
            } else if ch == '$' {
                if files.is_none() {
                    current.push('$');
                } else if index + 1 == length {
                    current.push('$');
                    break;
                } else {
                    index += 1;
                    let keyword = chars[index];
                    match parse_keyword(keyword) {
                        Some(Keyword::CurrentDir) => current.push_str(cwd),
                        Some(Keyword::File(file_keyword)) => {
                            push_file_keyword(
                                &mut tokens,
                                &mut current,
                                file_keyword,
                                files.unwrap_or(&[]),
                                in_quotes,
                            );
                        }
                        None => {
                            current.push('$');
                            current.push(keyword);
                        }
                    }
                }
            } else {
                current.push(ch);
            }
            index += 1;
        }

        if !current.is_empty() {
            tokens.push(current);
        }
        if tokens.is_empty() {
            tokens.push(String::new());
        }
        tokens
    }
}

/// Ключевое слово файла (без `$j`, который не зависит от файла).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileKeyword {
    Path,
    Name,
    Extension,
    NameWithoutExtension,
    Parent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Keyword {
    File(FileKeyword),
    CurrentDir,
}

const fn parse_keyword(ch: char) -> Option<Keyword> {
    match ch {
        'f' => Some(Keyword::File(FileKeyword::Path)),
        'n' => Some(Keyword::File(FileKeyword::Name)),
        'e' => Some(Keyword::File(FileKeyword::Extension)),
        'b' => Some(Keyword::File(FileKeyword::NameWithoutExtension)),
        'p' => Some(Keyword::File(FileKeyword::Parent)),
        'j' => Some(Keyword::CurrentDir),
        _ => None,
    }
}

fn push_file_keyword(
    tokens: &mut Vec<String>,
    current: &mut String,
    keyword: FileKeyword,
    files: &[FileHandle],
    in_quotes: bool,
) {
    let Some(first) = files.first() else {
        current.push('$');
        current.push(match keyword {
            FileKeyword::Path => 'f',
            FileKeyword::Name => 'n',
            FileKeyword::Extension => 'e',
            FileKeyword::NameWithoutExtension => 'b',
            FileKeyword::Parent => 'p',
        });
        return;
    };
    current.push_str(&file_keyword_replacement(keyword, first));
    if in_quotes {
        for file in &files[1..] {
            current.push(' ');
            current.push_str(&file_keyword_replacement(keyword, file));
        }
    } else if files.len() > 1 {
        tokens.push(std::mem::take(current));
        for (position, file) in files[1..].iter().enumerate() {
            if position + 2 < files.len() {
                tokens.push(file_keyword_replacement(keyword, file));
            } else {
                current.push_str(&file_keyword_replacement(keyword, file));
            }
        }
    }
}

fn file_keyword_replacement(keyword: FileKeyword, file: &FileHandle) -> String {
    match keyword {
        FileKeyword::Path => file.absolute_path(),
        FileKeyword::Name => file.name().to_owned(),
        FileKeyword::Extension => file.extension().unwrap_or("").to_owned(),
        FileKeyword::NameWithoutExtension => file.name_without_extension().to_owned(),
        FileKeyword::Parent => {
            file.parent().map(|parent| parent.absolute_path()).unwrap_or_default()
        }
    }
}

/// Аналог `String.trim()` Java: убирает символы `<= ' '` с обоих концов.
fn java_trim(text: &str) -> &str {
    let start =
        text.char_indices().find(|(_, ch)| *ch > ' ').map_or(text.len(), |(index, _)| index);
    let end = text
        .char_indices()
        .rev()
        .find(|(_, ch)| *ch > ' ')
        .map_or(0, |(index, ch)| index + ch.len_utf8());
    if start >= end { "" } else { &text[start..end] }
}

impl PartialEq for Command {
    fn eq(&self, other: &Self) -> bool {
        self.alias == other.alias
            && self.value == other.value
            && self.kind == other.kind
            && self.display_name() == other.display_name()
    }
}

impl Eq for Command {}

impl Hash for Command {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.alias.hash(state);
        self.value.hash(state);
        self.display_name().hash(state);
        self.kind.hash(state);
    }
}

impl fmt::Display for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.display_name {
            Some(display_name) => write!(f, "{}:{}:{}", self.alias, display_name, self.value),
            None => write!(f, "{}:{}", self.alias, self.value),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_vfs::{DummyFile, FileUrl, SchemeRegistry};
    use std::collections::hash_map::DefaultHasher;
    use std::sync::Arc;

    fn handle(location: &str, parent: Option<&str>) -> FileHandle {
        let registry = SchemeRegistry::with_builtin_handlers("");
        let url = FileUrl::parse(location, &registry).expect("url");
        let file = FileHandle::new(Arc::new(DummyFile::new(url)));
        if let Some(parent_location) = parent {
            let parent_url = FileUrl::parse(parent_location, &registry).expect("parent url");
            let parent = FileHandle::new(Arc::new(DummyFile::new(parent_url)));
            file.set_parent(Some(parent));
        }
        file
    }

    fn directory() -> FileHandle {
        handle("unknown://host/home/user", None)
    }

    fn text_file() -> FileHandle {
        handle("unknown://host/home/user/test.txt", Some("unknown://host/home/user"))
    }

    fn hash_of(command: &Command) -> u64 {
        let mut hasher = DefaultHasher::new();
        command.hash(&mut hasher);
        hasher.finish()
    }

    #[test]
    fn parse_xml__values__maps_like_java() {
        assert_eq!(CommandType::parse_xml(None), CommandType::Normal);
        assert_eq!(CommandType::parse_xml(Some("system")), CommandType::System);
        assert_eq!(CommandType::parse_xml(Some("invisible")), CommandType::Invisible);
        assert_eq!(CommandType::parse_xml(Some("SYSTEM")), CommandType::Normal);
        assert_eq!(CommandType::parse_xml(Some("")), CommandType::Normal);
    }

    #[test]
    fn xml_value__all_types__matches_java_tostring() {
        assert_eq!(CommandType::Normal.xml_value(), None);
        assert_eq!(CommandType::System.xml_value(), Some("system"));
        assert_eq!(CommandType::Invisible.xml_value(), Some("invisible"));
    }

    #[test]
    fn yaml_name__all_types__roundtrips() {
        for command_type in [CommandType::Normal, CommandType::System, CommandType::Invisible] {
            assert_eq!(CommandType::from_yaml_name(command_type.yaml_name()), Some(command_type));
        }
        assert_eq!(CommandType::Normal.yaml_name(), "NORMAL_COMMAND");
        assert_eq!(CommandType::System.yaml_name(), "SYSTEM_COMMAND");
        assert_eq!(CommandType::Invisible.yaml_name(), "INVISIBLE_COMMAND");
        assert_eq!(CommandType::from_yaml_name("system"), None);
        assert_eq!(CommandType::from_yaml_name(""), None);
    }

    #[test]
    fn new__defaults__normal_without_display_name() {
        let command = Command::new("alias", "ls -la");
        assert_eq!(command.alias(), "alias");
        assert_eq!(command.command(), "ls -la");
        assert_eq!(command.command_type(), CommandType::Normal);
        assert!(!command.is_display_name_set());
        assert_eq!(command.display_name(), "alias");
    }

    #[test]
    fn with_type_and_set_type__types__stored() {
        let command = Command::with_type("alias", "cmd", CommandType::System);
        assert_eq!(command.command_type(), CommandType::System);
        let changed = command.set_type(CommandType::Invisible);
        assert_eq!(changed.command_type(), CommandType::Invisible);
        assert_eq!(
            Command::new("a", "b").set_type(CommandType::System).command_type(),
            CommandType::System
        );
    }

    #[test]
    fn with_display_name__sets_flag_and_getter() {
        let command = Command::new("alias", "cmd").with_display_name("Display");
        assert!(command.is_display_name_set());
        assert_eq!(command.display_name(), "Display");
    }

    #[test]
    fn display__with_and_without_name__matches_java_tostring() {
        assert_eq!(Command::new("alias", "ls -la").to_string(), "alias:ls -la");
        assert_eq!(
            Command::new("alias", "ls -la").with_display_name("test").to_string(),
            "alias:test:ls -la"
        );
    }

    #[test]
    #[allow(clippy::many_single_char_names)]
    fn compare_java__orders_by_display_then_alias_then_command() {
        let a = Command::new("b", "z").with_display_name("A");
        let b = Command::new("a", "z").with_display_name("B");
        assert_eq!(a.compare_java(&b), Ordering::Less);
        let c = Command::new("b", "z").with_display_name("A");
        let d = Command::new("a", "z").with_display_name("A");
        assert_eq!(c.compare_java(&d), Ordering::Greater);
        let e = Command::new("a", "a").with_display_name("A");
        let f = Command::new("a", "b").with_display_name("A");
        assert_eq!(e.compare_java(&f), Ordering::Less);
        assert_eq!(e.compare_java(&e), Ordering::Equal);
    }

    #[test]
    fn compare_java__unicode__uses_utf16_units() {
        let emoji = Command::new("x", "😀").with_display_name("d");
        let replacement = Command::new("x", "�").with_display_name("d");
        assert_eq!(emoji.compare_java(&replacement), Ordering::Less);
    }

    #[test]
    fn partial_eq_and_hash__display_name_fallback__consistent() {
        let unset = Command::new("a", "c").set_type(CommandType::System);
        let explicit = Command::new("a", "c").with_display_name("a").set_type(CommandType::System);
        assert_eq!(unset, explicit);
        assert_eq!(hash_of(&unset), hash_of(&explicit));
        let other_type = Command::new("a", "c").with_display_name("a");
        assert_ne!(unset, other_type);
        let other_alias =
            Command::new("b", "c").with_display_name("a").set_type(CommandType::System);
        assert_ne!(unset, other_alias);
        let other_command =
            Command::new("a", "d").with_display_name("a").set_type(CommandType::System);
        assert_ne!(unset, other_command);
        let other_display =
            Command::new("a", "c").with_display_name("z").set_type(CommandType::System);
        assert_ne!(unset, other_display);
    }

    #[test]
    fn java_trim__ascii_whitespace_and_unicode__trims_like_java() {
        assert_eq!(java_trim("  a b \t\n"), "a b");
        assert_eq!(java_trim("   "), "");
        assert_eq!(java_trim(""), "");
        assert_eq!(java_trim("\u{a0}x\u{a0}"), "\u{a0}x\u{a0}");
    }

    #[test]
    fn tokenize__plain_commands__splits_like_java() {
        assert_eq!(Command::tokenize("ls -la", None, ""), ["ls", "-la"]);
        assert_eq!(Command::tokenize("ls     -la     ", None, ""), ["ls", "-la"]);
        assert_eq!(Command::tokenize("ls \"- l a\"", None, ""), ["ls", "\"- l a\""]);
        assert_eq!(
            Command::tokenize("ls \"-    l    a   \"", None, ""),
            ["ls", "\"-    l    a   \""]
        );
        assert_eq!(Command::tokenize("ls \\\"- l a", None, ""), ["ls", "\"-", "l", "a"]);
        assert_eq!(Command::tokenize("ls My\\ Documents", None, ""), ["ls", "My Documents"]);
        assert_eq!(
            Command::tokenize(
                "/usr/bin/find . -name \\\\*.java -exec sh -c \"echo {}; wc {}\" \\\\;",
                None,
                ""
            ),
            [
                "/usr/bin/find",
                ".",
                "-name",
                "\\*.java",
                "-exec",
                "sh",
                "-c",
                "\"echo {}; wc {}\"",
                "\\;"
            ]
        );
    }

    #[test]
    fn tokenize__empty_and_trailing_escape__matches_java() {
        assert_eq!(Command::tokenize("", None, ""), [""]);
        assert_eq!(Command::tokenize("   ", None, ""), [""]);
        assert_eq!(Command::tokenize("ls \\", None, ""), ["ls"]);
        assert_eq!(Command::tokenize("ls$", None, ""), ["ls$"]);
        assert_eq!(Command::tokenize("ls $", None, ""), ["ls", "$"]);
    }

    #[test]
    fn tokenize__illegal_keywords_and_no_substitution__kept_literal() {
        let files = [text_file()];
        assert_eq!(Command::tokenize("ls -la $", Some(&files), "/cwd"), ["ls", "-la", "$"]);
        assert_eq!(Command::tokenize("ls $a", None, ""), ["ls", "$a"]);
        assert_eq!(Command::tokenize("ls $ la", None, ""), ["ls", "$", "la"]);
        assert_eq!(Command::tokenize("ls $a", Some(&files), "/cwd"), ["ls", "$a"]);
        assert_eq!(Command::tokenize("ls $j", None, "/cwd"), ["ls", "$j"]);
    }

    #[test]
    fn tokenize__single_file_keywords__replaced() {
        let file = text_file();
        let directory = directory();
        assert_eq!(
            Command::tokenize("$f", Some(std::slice::from_ref(&file)), "/cwd"),
            ["unknown://host/home/user/test.txt"]
        );
        assert_eq!(
            Command::tokenize("$n", Some(std::slice::from_ref(&file)), "/cwd"),
            ["test.txt"]
        );
        assert_eq!(Command::tokenize("$e", Some(std::slice::from_ref(&file)), "/cwd"), ["txt"]);
        assert_eq!(Command::tokenize("$b", Some(std::slice::from_ref(&file)), "/cwd"), ["test"]);
        assert_eq!(
            Command::tokenize("$p", Some(std::slice::from_ref(&file)), "/cwd"),
            ["unknown://host/home/user"]
        );
        assert_eq!(Command::tokenize("$j", Some(std::slice::from_ref(&file)), "/cwd"), ["/cwd"]);
        assert_eq!(
            Command::tokenize("$n", Some(std::slice::from_ref(&directory)), "/cwd"),
            ["user"]
        );
        assert_eq!(Command::tokenize("$e", Some(std::slice::from_ref(&directory)), "/cwd"), [""]);
        assert_eq!(Command::tokenize("$p", Some(std::slice::from_ref(&directory)), "/cwd"), [""]);
        let orphan = handle("unknown://host/x", None);
        assert_eq!(Command::tokenize("$p", Some(std::slice::from_ref(&orphan)), "/cwd"), [""]);
    }

    #[test]
    fn tokenize__substitution_inside_token__matches_java() {
        let files = [text_file()];
        assert_eq!(
            Command::tokenize("ls$fla", Some(std::slice::from_ref(&files[0])), "/cwd"),
            ["lsunknown://host/home/user/test.txtla"]
        );
        assert_eq!(
            Command::tokenize("ls \"$f\"", Some(std::slice::from_ref(&files[0])), "/cwd"),
            ["ls", "\"unknown://host/home/user/test.txt\""]
        );
        assert_eq!(
            Command::tokenize("ls \\$f", Some(std::slice::from_ref(&files[0])), "/cwd"),
            ["ls", "$f"]
        );
    }

    #[test]
    fn tokenize__multiple_files__matches_java_rules() {
        let first = text_file();
        let second = handle("unknown://host/home/user/other.md", Some("unknown://host/home/user"));
        let files = [first, second];
        assert_eq!(
            Command::tokenize("$f", Some(&files), "/cwd"),
            ["unknown://host/home/user/test.txt", "unknown://host/home/user/other.md"]
        );
        assert_eq!(
            Command::tokenize("ls $f", Some(&files), "/cwd"),
            ["ls", "unknown://host/home/user/test.txt", "unknown://host/home/user/other.md"]
        );
        assert_eq!(
            Command::tokenize("ls \"$f\"", Some(&files), "/cwd"),
            ["ls", "\"unknown://host/home/user/test.txt unknown://host/home/user/other.md\""]
        );
        assert_eq!(
            Command::tokenize("ls $n", Some(&files), "/cwd"),
            ["ls", "test.txt", "other.md"]
        );
        assert_eq!(
            Command::tokenize("ls$fla", Some(&files), "/cwd"),
            ["lsunknown://host/home/user/test.txt", "unknown://host/home/user/other.mdla"]
        );
        assert_eq!(Command::tokenize("$j", Some(&files), "/cwd"), ["/cwd"]);
        assert_eq!(
            Command::tokenize("$f $j $n", Some(&files), "/cwd"),
            [
                "unknown://host/home/user/test.txt",
                "unknown://host/home/user/other.md",
                "/cwd",
                "test.txt",
                "other.md"
            ]
        );
    }

    #[test]
    fn tokenize__empty_files_slice__keeps_file_keywords_but_expands_cwd() {
        let files: [FileHandle; 0] = [];
        assert_eq!(Command::tokenize("ls $f", Some(&files), "/cwd"), ["ls", "$f"]);
        assert_eq!(Command::tokenize("ls $j", Some(&files), "/cwd"), ["ls", "/cwd"]);
    }

    #[test]
    fn tokens_and_wrappers__return_expected_tokens() {
        let command = Command::new("alias", "ls $f");
        let file = text_file();
        assert_eq!(command.tokens(), ["ls", "$f"]);
        assert_eq!(
            command.tokens_for_file(&file, "/cwd"),
            ["ls", "unknown://host/home/user/test.txt"]
        );
        assert_eq!(
            command.tokens_for_files(&[file], "/cwd"),
            ["ls", "unknown://host/home/user/test.txt"]
        );
    }

    #[test]
    fn has_selected_file_keyword__tokens__detects_prefixes_like_java() {
        for text in ["$f", "$n", "$e", "$b", "$p", "x $fx", "ls $f"] {
            assert!(Command::new("a", text).has_selected_file_keyword(), "{text}");
        }
        for text in ["$j", "$a", "ls", "ls$f", "\"$f\"", "echo $ x", ""] {
            assert!(!Command::new("a", text).has_selected_file_keyword(), "{text}");
        }
    }
}
