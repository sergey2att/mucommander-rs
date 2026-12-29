//! XDG base directories и `user-dirs.dirs` (freedesktop Desktop Entry/Base
//! Directory Specifications).
//!
//! Поддерживаются `$XDG_CONFIG_HOME`, `$XDG_DATA_HOME`, `$XDG_CONFIG_DIRS`,
//! `$XDG_DATA_DIRS`, а также каталоги пользователя (`~/Desktop` и др.,
//! «рабочая папка»/рабочий стол).
//!
//! Значения переменных и файла разбираются без паник; относительные пути
//! игнорируются, как требует спецификация.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::probe::SystemProbe;

/// Домашний каталог пользователя (`HOME` на Unix).
#[must_use]
pub fn home_dir(probe: &dyn SystemProbe) -> Option<PathBuf> {
    probe.env("HOME").filter(|home| !home.is_empty()).map(PathBuf::from)
}

/// Базовый каталог конфигурации (`$XDG_CONFIG_HOME` или `~/.config`).
///
/// Относительное значение переменной игнорируется, как требует XDG Base
/// Directory Specification.
#[must_use]
pub fn config_home(probe: &dyn SystemProbe) -> Option<PathBuf> {
    base_dir(probe, "XDG_CONFIG_HOME", ".config")
}

/// Базовый каталог данных (`$XDG_DATA_HOME` или `~/.local/share`).
#[must_use]
pub fn data_home(probe: &dyn SystemProbe) -> Option<PathBuf> {
    base_dir(probe, "XDG_DATA_HOME", ".local/share")
}

/// Базовый каталог данных (`XDG_DATA_HOME` или `~/.local/share`) в виде
/// пути для передачи в [`crate::trash`]/[`crate::desktop_entry`].
#[must_use]
pub fn data_home_or(probe: &dyn SystemProbe, home: &Path) -> PathBuf {
    probe
        .env("XDG_DATA_HOME")
        .filter(|value| is_absolute(value))
        .map_or_else(|| home.join(".local/share"), PathBuf::from)
}

/// Каталоги данных (`$XDG_DATA_DIRS`, по умолчанию
/// `/usr/local/share:/usr/share`); относительные и пустые элементы
/// отбрасываются.
#[must_use]
pub fn data_dirs(probe: &dyn SystemProbe) -> Vec<PathBuf> {
    dirs_with_default(probe, "XDG_DATA_DIRS", &["/usr/local/share", "/usr/share"])
}

/// Каталоги конфигурации (`$XDG_CONFIG_DIRS`, по умолчанию `/etc/xdg`).
#[must_use]
pub fn config_dirs(probe: &dyn SystemProbe) -> Vec<PathBuf> {
    dirs_with_default(probe, "XDG_CONFIG_DIRS", &["/etc/xdg"])
}

fn base_dir(probe: &dyn SystemProbe, variable: &str, default_suffix: &str) -> Option<PathBuf> {
    if let Some(value) = probe.env(variable)
        && !value.is_empty()
        && is_absolute(&value)
    {
        return Some(PathBuf::from(value));
    }
    home_dir(probe).map(|home| home.join(default_suffix))
}

fn dirs_with_default(probe: &dyn SystemProbe, variable: &str, defaults: &[&str]) -> Vec<PathBuf> {
    let parsed: Vec<PathBuf> = probe
        .env(variable)
        .filter(|value| !value.is_empty())
        .map(|value| {
            value
                .split(':')
                .filter(|entry| !entry.is_empty() && is_absolute(entry))
                .map(PathBuf::from)
                .collect()
        })
        .unwrap_or_default();
    if parsed.is_empty() { defaults.iter().map(PathBuf::from).collect() } else { parsed }
}

fn is_absolute(value: &str) -> bool {
    Path::new(value).is_absolute()
}

/// Каталоги пользователя из `~/.config/user-dirs.dirs`
/// (`XDG_DESKTOP_DIR`, `XDG_DOWNLOAD_DIR`, …).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UserDirs {
    entries: BTreeMap<String, PathBuf>,
}

impl UserDirs {
    /// Разбирает текст `user-dirs.dirs` относительно домашнего каталога
    /// `home`.
    ///
    /// Поддерживаются комментарии `#`, пустые строки, значения в двойных
    /// кавычках, экранирование `\"`/`\\`/`\$` и подстановка `$HOME` /
    /// `${HOME}`. Относительные пути и строки без `=` игнорируются.
    #[must_use]
    pub fn parse(text: &str, home: &Path) -> Self {
        let home_text = home.to_string_lossy();
        let mut entries = BTreeMap::new();
        for raw_line in text.lines() {
            let line = raw_line.trim().trim_start_matches('\u{feff}').trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, raw_value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            if !key.starts_with("XDG_") || !key.ends_with("_DIR") {
                continue;
            }
            let Some(value) = unquote(raw_value.trim()) else {
                continue;
            };
            let expanded = expand_home(&value, &home_text);
            if expanded.is_empty() || !is_absolute(&expanded) {
                continue;
            }
            entries.insert(key.to_owned(), PathBuf::from(expanded));
        }
        Self { entries }
    }

    /// Значение каталога по ключу (`XDG_DESKTOP_DIR` и т.п.).
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Path> {
        self.entries.get(key).map(PathBuf::as_path)
    }

    fn dir_or(&self, key: &str, home: &Path, default_name: &str) -> PathBuf {
        self.entries.get(key).cloned().unwrap_or_else(|| home.join(default_name))
    }

    /// Рабочий стол (`XDG_DESKTOP_DIR`, по умолчанию `~/Desktop`).
    #[must_use]
    pub fn desktop_dir(&self, home: &Path) -> PathBuf {
        self.dir_or("XDG_DESKTOP_DIR", home, "Desktop")
    }

    /// Документы (`XDG_DOCUMENTS_DIR`, по умолчанию `~/Documents`).
    #[must_use]
    pub fn documents_dir(&self, home: &Path) -> PathBuf {
        self.dir_or("XDG_DOCUMENTS_DIR", home, "Documents")
    }

    /// Загрузки (`XDG_DOWNLOAD_DIR`, по умолчанию `~/Downloads`).
    #[must_use]
    pub fn download_dir(&self, home: &Path) -> PathBuf {
        self.dir_or("XDG_DOWNLOAD_DIR", home, "Downloads")
    }

    /// Музыка (`XDG_MUSIC_DIR`, по умолчанию `~/Music`).
    #[must_use]
    pub fn music_dir(&self, home: &Path) -> PathBuf {
        self.dir_or("XDG_MUSIC_DIR", home, "Music")
    }

    /// Изображения (`XDG_PICTURES_DIR`, по умолчанию `~/Pictures`).
    #[must_use]
    pub fn pictures_dir(&self, home: &Path) -> PathBuf {
        self.dir_or("XDG_PICTURES_DIR", home, "Pictures")
    }

    /// Видео (`XDG_VIDEOS_DIR`, по умолчанию `~/Videos`).
    #[must_use]
    pub fn videos_dir(&self, home: &Path) -> PathBuf {
        self.dir_or("XDG_VIDEOS_DIR", home, "Videos")
    }

    /// Общие файлы (`XDG_PUBLICSHARE_DIR`, по умолчанию `~/Public`).
    #[must_use]
    pub fn public_share_dir(&self, home: &Path) -> PathBuf {
        self.dir_or("XDG_PUBLICSHARE_DIR", home, "Public")
    }

    /// Шаблоны (`XDG_TEMPLATES_DIR`, по умолчанию `~/Templates`).
    #[must_use]
    pub fn templates_dir(&self, home: &Path) -> PathBuf {
        self.dir_or("XDG_TEMPLATES_DIR", home, "Templates")
    }

    /// Загружает `user-dirs.dirs` из `config_home(probe)`; при отсутствии
    /// файла или ошибке чтения возвращает значения по умолчанию.
    #[must_use]
    pub fn load(probe: &dyn SystemProbe) -> Self {
        let Some(home) = home_dir(probe) else {
            return Self::default();
        };
        let Some(file) = config_home(probe).map(|dir| dir.join("user-dirs.dirs")) else {
            return Self::default();
        };
        let Ok(text) = std::fs::read_to_string(file) else {
            return Self::default();
        };
        Self::parse(&text, &home)
    }
}

fn unquote(value: &str) -> Option<String> {
    let inner = value.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            out.push(chars.next()?);
        } else {
            out.push(ch);
        }
    }
    Some(out)
}

fn expand_home(value: &str, home: &str) -> String {
    if let Some(rest) = value.strip_prefix("${HOME}") {
        return format!("{home}{rest}");
    }
    if let Some(rest) = value.strip_prefix("$HOME") {
        return format!("{home}{rest}");
    }
    value.to_owned()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use mc_testkit::TempDir;

    use super::*;
    use crate::test_support::MockProbe;

    #[test]
    fn home_dir__present_missing_and_empty__matches_env() {
        let probe = MockProbe::default().env("HOME", "/home/fixture");
        assert_eq!(home_dir(&probe), Some(PathBuf::from("/home/fixture")));
        let empty = MockProbe::default().env("HOME", "");
        assert_eq!(home_dir(&empty), None);
        assert_eq!(home_dir(&MockProbe::default()), None);
    }

    #[test]
    fn base_dirs__absolute_env_overrides_and_relative_ignored__fallback_to_home() {
        let probe = MockProbe::default()
            .env("HOME", "/home/fixture")
            .env("XDG_CONFIG_HOME", "/cfg")
            .env("XDG_DATA_HOME", "relative/data");
        assert_eq!(config_home(&probe), Some(PathBuf::from("/cfg")));
        assert_eq!(data_home(&probe), Some(PathBuf::from("/home/fixture/.local/share")));
        assert_eq!(
            data_home_or(&probe, Path::new("/home/fixture")),
            PathBuf::from("/home/fixture/.local/share")
        );
        let absolute = MockProbe::default().env("XDG_DATA_HOME", "/data");
        assert_eq!(data_home(&absolute), Some(PathBuf::from("/data")));
        assert_eq!(data_home_or(&absolute, Path::new("/home/fixture")), PathBuf::from("/data"));
        assert_eq!(config_home(&MockProbe::default()), None);
        assert_eq!(data_home(&MockProbe::default()), None);
    }

    #[test]
    fn dirs__list_parsing__filters_relative_and_uses_defaults() {
        let probe = MockProbe::default()
            .env("XDG_DATA_DIRS", "/opt/share::relative:/usr/share/")
            .env("XDG_CONFIG_DIRS", "/etc/custom");
        assert_eq!(
            data_dirs(&probe),
            vec![PathBuf::from("/opt/share"), PathBuf::from("/usr/share/")]
        );
        assert_eq!(config_dirs(&probe), vec![PathBuf::from("/etc/custom")]);
        assert_eq!(
            data_dirs(&MockProbe::default()),
            vec![PathBuf::from("/usr/local/share"), PathBuf::from("/usr/share")]
        );
        assert_eq!(config_dirs(&MockProbe::default()), vec![PathBuf::from("/etc/xdg")]);
        let only_relative = MockProbe::default().env("XDG_DATA_DIRS", "relative:./x");
        assert_eq!(
            data_dirs(&only_relative),
            vec![PathBuf::from("/usr/local/share"), PathBuf::from("/usr/share")]
        );
        assert_eq!(
            config_dirs(&MockProbe::default().env("XDG_CONFIG_DIRS", "")),
            vec![PathBuf::from("/etc/xdg")]
        );
    }

    #[test]
    fn user_dirs_parse__entries_escapes_and_expansion__parsed() {
        let text = "\u{feff}# comment\n\nXDG_DESKTOP_DIR=\"$HOME/Рабочий стол\"\n\
                    XDG_DOWNLOAD_DIR=\"${HOME}/Downloads\"\n\
                    XDG_MUSIC_DIR=\"/absolute/music\"\n\
                    BAD_KEY=\"/x\"\n\
                    XDG_PICTURES_DIR=\"relative/pics\"\n\
                    XDG_VIDEOS_DIR=\"\\\"quoted\\\"\"\n\
                    XDG_BROKEN_DIR=\"unterminated\n\
                    no_equals\n\
                    XDG_ESCAPE_DIR=\"$HOME/a\\$b\"\n";
        let dirs = UserDirs::parse(text, Path::new("/home/fixture"));
        assert_eq!(dirs.get("XDG_DESKTOP_DIR"), Some(Path::new("/home/fixture/Рабочий стол")));
        assert_eq!(dirs.get("XDG_DOWNLOAD_DIR"), Some(Path::new("/home/fixture/Downloads")));
        assert_eq!(dirs.get("XDG_MUSIC_DIR"), Some(Path::new("/absolute/music")));
        assert_eq!(dirs.get("XDG_PICTURES_DIR"), None);
        assert_eq!(dirs.get("BAD_KEY"), None);
        assert_eq!(dirs.get("XDG_VIDEOS_DIR"), None);
        assert_eq!(dirs.get("XDG_ESCAPE_DIR"), Some(Path::new("/home/fixture/a$b")));
        assert_eq!(dirs.get("XDG_MISSING_DIR"), None);
        let empty = UserDirs::parse("XDG_EMPTY_DIR=\"\"\n", Path::new("/home/fixture"));
        assert_eq!(empty.get("XDG_EMPTY_DIR"), None);
    }

    #[test]
    fn user_dirs_getters__defaults_and_overrides__return_paths() {
        let home = Path::new("/home/fixture");
        let defaults = UserDirs::default();
        assert_eq!(defaults.desktop_dir(home), home.join("Desktop"));
        assert_eq!(defaults.documents_dir(home), home.join("Documents"));
        assert_eq!(defaults.download_dir(home), home.join("Downloads"));
        assert_eq!(defaults.music_dir(home), home.join("Music"));
        assert_eq!(defaults.pictures_dir(home), home.join("Pictures"));
        assert_eq!(defaults.videos_dir(home), home.join("Videos"));
        assert_eq!(defaults.public_share_dir(home), home.join("Public"));
        assert_eq!(defaults.templates_dir(home), home.join("Templates"));
        let dirs = UserDirs::parse(
            "XDG_DESKTOP_DIR=\"/d\"\nXDG_DOCUMENTS_DIR=\"/doc\"\nXDG_DOWNLOAD_DIR=\"/dl\"\n\
             XDG_MUSIC_DIR=\"/m\"\nXDG_PICTURES_DIR=\"/p\"\nXDG_VIDEOS_DIR=\"/v\"\n\
             XDG_PUBLICSHARE_DIR=\"/pub\"\nXDG_TEMPLATES_DIR=\"/t\"\n",
            home,
        );
        assert_eq!(dirs.desktop_dir(home), Path::new("/d"));
        assert_eq!(dirs.documents_dir(home), Path::new("/doc"));
        assert_eq!(dirs.download_dir(home), Path::new("/dl"));
        assert_eq!(dirs.music_dir(home), Path::new("/m"));
        assert_eq!(dirs.pictures_dir(home), Path::new("/p"));
        assert_eq!(dirs.videos_dir(home), Path::new("/v"));
        assert_eq!(dirs.public_share_dir(home), Path::new("/pub"));
        assert_eq!(dirs.templates_dir(home), Path::new("/t"));
    }

    #[test]
    fn user_dirs_load__file_present_missing_or_home_absent__falls_back() {
        let temp = TempDir::new("os-linux-xdg").expect("temp dir");
        let config = temp.path().join("config");
        fs::create_dir_all(&config).expect("mkdir config");
        fs::write(config.join("user-dirs.dirs"), "XDG_DESKTOP_DIR=\"$HOME/Desk\"\n")
            .expect("write user dirs");
        let probe = MockProbe::default()
            .env("HOME", temp.path().to_string_lossy())
            .env("XDG_CONFIG_HOME", config.to_string_lossy());
        let loaded = UserDirs::load(&probe);
        assert_eq!(loaded.desktop_dir(temp.path()), temp.path().join("Desk"));
        let missing = MockProbe::default()
            .env("HOME", temp.path().to_string_lossy())
            .env("XDG_CONFIG_HOME", temp.path().join("missing").to_string_lossy());
        assert_eq!(UserDirs::load(&missing), UserDirs::default());
        assert_eq!(UserDirs::load(&MockProbe::default()), UserDirs::default());
        let no_config_dir = MockProbe::default().env("HOME", temp.path().to_string_lossy());
        let loaded_default = UserDirs::load(&no_config_dir);
        assert_eq!(loaded_default, UserDirs::default());
    }
}
