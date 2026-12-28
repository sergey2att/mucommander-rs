//! Канонизация путей (`PathCanonizer`/`DefaultPathCanonizer`).

/// Превращает путь в канонический вид (факторизация `.`/`..`).
pub trait PathCanonizer: Send + Sync {
    /// Возвращает канонический путь; контракт не гарантирует ведущий `/`.
    fn canonize(&self, path: &str) -> String;
}

/// Канонизатор Java-оригинала: удаляет `.`, пустые фрагменты и `..`,
/// опционально заменяет фрагмент `~` на заданную строку.
///
/// Поведение повторяет `DefaultPathCanonizer.canonize` (включая сохранение
/// ведущего и завершающего разделителя), но с защитой от зацикливания, если
/// замена `~` сама содержит фрагмент `~`: такой вставленный текст повторно не
/// заменяется.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefaultPathCanonizer {
    separator: String,
    tilde_replacement: Option<String>,
}

impl DefaultPathCanonizer {
    /// Создаёт канонизатор с разделителем `separator` и заменой `~` (если задана).
    #[must_use]
    pub fn new(separator: &str, tilde_replacement: Option<&str>) -> Self {
        Self {
            separator: separator.to_owned(),
            tilde_replacement: tilde_replacement.map(str::to_owned),
        }
    }
}

impl PathCanonizer for DefaultPathCanonizer {
    fn canonize(&self, path: &str) -> String {
        if path == "/" || self.separator.is_empty() {
            return path.to_owned();
        }
        let separator = self.separator.as_str();
        let separator_len = separator.len();
        let mut current = path.to_owned();
        let mut directories: Vec<String> = Vec::new();
        let mut position = 0_usize;
        let mut replacement_end = 0_usize;

        loop {
            let next = current[position..].find(separator).map(|offset| position + offset);
            let (dir, dir_without_separator, next_position) = next.map_or_else(
                || {
                    let tail = &current[position..];
                    (tail.to_owned(), tail.to_owned(), None)
                },
                |index| {
                    let end = index + separator_len;
                    (
                        current[position..end].to_owned(),
                        current[position..index].to_owned(),
                        Some(end),
                    )
                },
            );

            if (dir_without_separator.is_empty() && !directories.is_empty())
                || dir_without_separator == "."
            {
                match next_position {
                    Some(next) => {
                        position = next;
                        continue;
                    }
                    None => break,
                }
            }
            if dir_without_separator == ".." {
                directories.pop();
                match next_position {
                    Some(next) => {
                        position = next;
                        continue;
                    }
                    None => break,
                }
            }
            if dir_without_separator == "~"
                && position >= replacement_end
                && let Some(tilde) = self.tilde_replacement.as_deref()
            {
                let prefix = current.get(..position).unwrap_or_default();
                let suffix = current.get(position + 1..).unwrap_or_default();
                current = format!("{prefix}{tilde}{suffix}");
                replacement_end = position + tilde.len();
                continue;
            }

            directories.push(dir);
            match next_position {
                Some(next) => position = next,
                None => break,
            }
        }

        directories.concat()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonize__slash_path__returns_unchanged() {
        let canonizer = DefaultPathCanonizer::new("/", None);
        assert_eq!(canonizer.canonize("/"), "/");
    }

    #[test]
    fn canonize__empty_separator__returns_input() {
        let canonizer = DefaultPathCanonizer::new("", None);
        assert_eq!(canonizer.canonize("a/b"), "a/b");
        assert_eq!(canonizer.canonize("/"), "/");
    }

    #[test]
    fn canonize__dots_and_empty_fragments__factored_out() {
        let canonizer = DefaultPathCanonizer::new("/", None);
        assert_eq!(canonizer.canonize("/home/maxence/../.."), "/");
        assert_eq!(canonizer.canonize("/home/maxence/.."), "/home/");
        assert_eq!(canonizer.canonize("/home/maxence/."), "/home/maxence/");
        assert_eq!(canonizer.canonize("/home//maxence//"), "/home/maxence/");
        assert_eq!(canonizer.canonize("/././."), "/");
        assert_eq!(canonizer.canonize("/../../.."), "");
        assert_eq!(canonizer.canonize("/1/.././1/./2//./.././../"), "/");
        assert_eq!(canonizer.canonize(""), "");
        assert_eq!(canonizer.canonize("a/b/../c"), "a/c");
    }

    #[test]
    fn canonize__tilde__replaced_when_configured() {
        let canonizer = DefaultPathCanonizer::new("/", Some("/home/maxence"));
        assert_eq!(canonizer.canonize("~"), "/home/maxence");
        assert_eq!(canonizer.canonize("~/blah"), "/home/maxence/blah");
        assert_eq!(canonizer.canonize("/tmp/~/x"), "/tmp/home/maxence/x");
    }

    #[test]
    fn canonize__tilde_without_replacement__kept() {
        let canonizer = DefaultPathCanonizer::new("/", None);
        assert_eq!(canonizer.canonize("~"), "~");
        assert_eq!(canonizer.canonize("~/blah"), "~/blah");
    }

    #[test]
    fn canonize__self_referential_tilde_replacement__terminates() {
        let canonizer = DefaultPathCanonizer::new("/", Some("~"));
        assert_eq!(canonizer.canonize("~"), "~");
        let growing = DefaultPathCanonizer::new("/", Some("~/x"));
        assert_eq!(growing.canonize("~"), "~/x");
    }

    #[test]
    fn canonize__backslash_separator__works() {
        let canonizer = DefaultPathCanonizer::new("\\", None);
        assert_eq!(canonizer.canonize("C:\\Users\\maxence\\..\\docs\\"), "C:\\Users\\docs\\");
        let tilde = DefaultPathCanonizer::new("\\", Some("C:\\Users\\maxence"));
        assert_eq!(tilde.canonize("~\\blah"), "C:\\Users\\maxence\\blah");
    }

    #[test]
    fn canonize__unicode_fragments__preserved() {
        let canonizer = DefaultPathCanonizer::new("/", None);
        assert_eq!(canonizer.canonize("/домашний/файл/../документы/"), "/домашний/документы/");
    }

    #[test]
    fn new__clone_and_eq__preserve_configuration() {
        let canonizer = DefaultPathCanonizer::new("/", Some("/home"));
        assert_eq!(canonizer.clone(), canonizer);
        assert_eq!(canonizer, DefaultPathCanonizer::new("/", Some("/home")));
        assert_ne!(canonizer, DefaultPathCanonizer::new("/", None));
    }
}
