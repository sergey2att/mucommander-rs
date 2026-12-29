//! Разбиение пути на имена файлов и разделители (`PathTokenizer`
//! Java-оригинала).
//!
//! Токенайзер не проверяет корректность пути: допускаются смешанные
//! разделители и несколько разделителей подряд (они собираются в
//! [`PathTokenizer::last_separator`]). Поддерживается прямой и обратный
//! (`reverse_order`) порядок обхода.
//!
//! Отличия от Java-оригинала:
//!
//! - `nextFilename()` возвращает `Option<String>` вместо исключения
//!   `NoSuchElementException`;
//! - вместо `Enumeration` реализован `Iterator<Item = String>`.

/// Разделители пути по умолчанию (`PathTokenizer.DEFAULT_SEPARATORS`).
pub const DEFAULT_SEPARATORS: &str = "/\\";

/// Разбивает путь на имена файлов и разделители (`PathTokenizer`).
///
/// Токены хранятся как диапазоны байт исходного пути; `current_path`
/// возвращает уже обработанную часть (для прямого порядка) или ещё не
/// обработанную (для обратного).
#[derive(Debug, Clone)]
pub struct PathTokenizer {
    path: String,
    reverse_order: bool,
    tokens: Vec<(usize, usize, bool)>,
    current_index: usize,
    current_len: usize,
    last_separator: String,
}

impl PathTokenizer {
    /// Создаёт токенайзер с разделителями по умолчанию и прямым порядком
    /// (`PathTokenizer(String)`).
    #[must_use]
    pub fn new(path: &str) -> Self {
        Self::with_options(path, DEFAULT_SEPARATORS, false)
    }

    /// Создаёт токенайзер с заданными разделителями и порядком
    /// (`PathTokenizer(String, String, boolean)`).
    #[must_use]
    pub fn with_options(path: &str, separators: &str, reverse_order: bool) -> Self {
        let mut tokens = tokenize(path, separators);
        if reverse_order {
            tokens.reverse();
        }
        let mut tokenizer = Self {
            path: path.to_owned(),
            reverse_order,
            tokens,
            current_index: 0,
            current_len: if reverse_order { path.len() } else { 0 },
            last_separator: String::new(),
        };
        tokenizer.skip_separators();
        tokenizer
    }

    /// Есть ли ещё имена файлов (`hasMoreFilenames`).
    #[must_use]
    pub const fn has_more_filenames(&self) -> bool {
        self.current_index < self.tokens.len()
    }

    /// Следующее имя файла (`nextFilename`) или `None`, если токены кончились.
    pub fn next_filename(&mut self) -> Option<String> {
        let &(start, end, _) = self.tokens.get(self.current_index)?;
        self.current_index += 1;
        self.handle_token(end - start);
        self.skip_separators();
        Some(self.path[start..end].to_owned())
    }

    /// Текущая обработанная часть пути (`getCurrentPath`); при обратном
    /// порядке — ещё не обработанная часть.
    #[must_use]
    pub fn current_path(&self) -> &str {
        &self.path[..self.current_len]
    }

    /// Последняя строка разделителей (`getLastSeparator`).
    #[must_use]
    pub fn last_separator(&self) -> &str {
        &self.last_separator
    }

    const fn handle_token(&mut self, token_len: usize) {
        if self.reverse_order {
            self.current_len -= token_len;
        } else {
            self.current_len += token_len;
        }
    }

    fn skip_separators(&mut self) {
        let mut last_separator = String::new();
        while let Some(&(start, end, is_separator)) = self.tokens.get(self.current_index) {
            if !is_separator {
                break;
            }
            last_separator.push_str(&self.path[start..end]);
            self.handle_token(end - start);
            self.current_index += 1;
        }
        self.last_separator = last_separator;
    }
}

impl Iterator for PathTokenizer {
    type Item = String;

    fn next(&mut self) -> Option<Self::Item> {
        self.next_filename()
    }
}

/// Разбирает `path` на токены: одиночные символы-разделители и непрерывные
/// последовательности прочих символов.
fn tokenize(path: &str, separators: &str) -> Vec<(usize, usize, bool)> {
    let mut tokens = Vec::new();
    let mut token_start: Option<usize> = None;
    for (index, ch) in path.char_indices() {
        if separators.contains(ch) {
            if let Some(start) = token_start.take() {
                tokens.push((start, index, false));
            }
            tokens.push((index, index + ch.len_utf8(), true));
        } else if token_start.is_none() {
            token_start = Some(index);
        }
    }
    if let Some(start) = token_start {
        tokens.push((start, path.len(), false));
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new__unix_path__iterates_names_and_separators() {
        let mut tokenizer = PathTokenizer::new("/Users/maxence/Temp/");
        assert_eq!(tokenizer.last_separator(), "/");
        assert_eq!(tokenizer.current_path(), "/");
        assert!(tokenizer.has_more_filenames());
        assert_eq!(tokenizer.next_filename().as_deref(), Some("Users"));
        assert_eq!(tokenizer.last_separator(), "/");
        assert_eq!(tokenizer.current_path(), "/Users/");
        assert_eq!(tokenizer.next_filename().as_deref(), Some("maxence"));
        assert_eq!(tokenizer.current_path(), "/Users/maxence/");
        assert_eq!(tokenizer.next_filename().as_deref(), Some("Temp"));
        assert_eq!(tokenizer.last_separator(), "/");
        assert_eq!(tokenizer.current_path(), "/Users/maxence/Temp/");
        assert!(!tokenizer.has_more_filenames());
        assert_eq!(tokenizer.next_filename(), None);
    }

    #[test]
    fn with_options__mixed_and_repeated_separators__groups_separators() {
        let mut tokenizer = PathTokenizer::new("/C:\\\\this///is/");
        assert_eq!(tokenizer.last_separator(), "/");
        assert_eq!(tokenizer.next_filename().as_deref(), Some("C:"));
        assert_eq!(tokenizer.last_separator(), "\\\\");
        assert_eq!(tokenizer.current_path(), "/C:\\\\");
        assert_eq!(tokenizer.next_filename().as_deref(), Some("this"));
        assert_eq!(tokenizer.last_separator(), "///");
        assert_eq!(tokenizer.next_filename().as_deref(), Some("is"));
        assert_eq!(tokenizer.last_separator(), "/");
        assert!(!tokenizer.has_more_filenames());
    }

    #[test]
    fn new__empty_and_only_separators__has_no_names() {
        let mut empty = PathTokenizer::new("");
        assert_eq!(empty.last_separator(), "");
        assert_eq!(empty.current_path(), "");
        assert!(!empty.has_more_filenames());
        assert_eq!(empty.next_filename(), None);

        let mut only = PathTokenizer::new("///");
        assert_eq!(only.last_separator(), "///");
        assert_eq!(only.current_path(), "///");
        assert!(!only.has_more_filenames());
        assert_eq!(only.next_filename(), None);
    }

    #[test]
    fn with_options__reverse_order__returns_names_right_to_left() {
        let mut tokenizer = PathTokenizer::with_options("/Users/maxence/Temp/", "/\\", true);
        assert_eq!(tokenizer.last_separator(), "/");
        assert_eq!(tokenizer.current_path(), "/Users/maxence/Temp");
        assert_eq!(tokenizer.next_filename().as_deref(), Some("Temp"));
        assert_eq!(tokenizer.last_separator(), "/");
        assert_eq!(tokenizer.current_path(), "/Users/maxence");
        assert_eq!(tokenizer.next_filename().as_deref(), Some("maxence"));
        assert_eq!(tokenizer.current_path(), "/Users");
        assert_eq!(tokenizer.next_filename().as_deref(), Some("Users"));
        assert_eq!(tokenizer.last_separator(), "/");
        assert_eq!(tokenizer.current_path(), "");
        assert!(!tokenizer.has_more_filenames());
        assert_eq!(tokenizer.next_filename(), None);
    }

    #[test]
    fn with_options__windows_and_root_paths__tokenize() {
        let mut windows = PathTokenizer::new("C:\\temp\\");
        assert_eq!(windows.last_separator(), "");
        assert_eq!(windows.next_filename().as_deref(), Some("C:"));
        assert_eq!(windows.last_separator(), "\\");
        assert_eq!(windows.next_filename().as_deref(), Some("temp"));
        assert_eq!(windows.last_separator(), "\\");
        assert!(!windows.has_more_filenames());

        let root = PathTokenizer::new("/");
        assert_eq!(root.last_separator(), "/");
        assert!(!root.has_more_filenames());
    }

    #[test]
    fn with_options__custom_separators__splits_only_by_them() {
        let mut tokenizer = PathTokenizer::with_options("a/b.c/d", ".", false);
        assert_eq!(tokenizer.last_separator(), "");
        assert_eq!(tokenizer.next_filename().as_deref(), Some("a/b"));
        assert_eq!(tokenizer.last_separator(), ".");
        assert_eq!(tokenizer.next_filename().as_deref(), Some("c/d"));
        assert!(!tokenizer.has_more_filenames());
    }

    #[test]
    fn with_options__unicode_path__slices_on_char_boundaries() {
        let mut tokenizer = PathTokenizer::new("/домашний/файл.txt");
        assert_eq!(tokenizer.last_separator(), "/");
        assert_eq!(tokenizer.next_filename().as_deref(), Some("домашний"));
        assert_eq!(tokenizer.last_separator(), "/");
        assert_eq!(tokenizer.next_filename().as_deref(), Some("файл.txt"));
    }

    #[test]
    fn iterator__collect__reconstructs_forward_path() {
        let path = "/C:\\\\this///is/not\\\\a\\valid//path//but/we\\let//it\\parse/";
        let mut tokenizer = PathTokenizer::new(path);
        let mut reconstructed = tokenizer.last_separator().to_owned();
        while let Some(name) = tokenizer.next() {
            reconstructed.push_str(&name);
            reconstructed.push_str(tokenizer.last_separator());
        }
        assert_eq!(reconstructed, path);
    }

    #[test]
    fn with_options__default_separators_const__matches_java() {
        assert_eq!(DEFAULT_SEPARATORS, "/\\");
    }
}
