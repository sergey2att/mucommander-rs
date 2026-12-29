//! Предпочтительные кодировки (`EncodingPreferences` из
//! `mucommander-encoding`).

use mc_prefs::{MuPreference, Preferences};

use crate::charset::Charset;

/// Список кодировок по умолчанию (`EncodingPreferences.DEFAULT_PREFERRED_ENCODINGS`).
pub const DEFAULT_PREFERRED_ENCODINGS: [&str; 11] = [
    "UTF-8",
    "UTF-16",
    "ISO-8859-1",
    "windows-1252",
    "KOI8-R",
    "Big5",
    "GB18030",
    "EUC-KR",
    "Shift_JIS",
    "ISO-2022-JP",
    "EUC-JP",
];

fn filter_supported<'a, I>(names: I) -> Vec<String>
where
    I: IntoIterator<Item = &'a str>,
{
    names
        .into_iter()
        .filter(|encoding| Charset::is_supported(encoding))
        .map(str::to_owned)
        .collect()
}

/// Кодировки по умолчанию, поддерживаемые charset-слоем
/// (`EncodingPreferences.getDefaultPreferredEncodings`).
///
/// В Java каждая кодировка проверяется через `Charset.isSupported`; все 11
/// входят в `encoding_rs`/собственный набор, поэтому список совпадает с
/// [`DEFAULT_PREFERRED_ENCODINGS`].
#[must_use]
pub fn default_preferred_encodings() -> Vec<String> {
    filter_supported(DEFAULT_PREFERRED_ENCODINGS)
}

/// Читает список предпочтительных кодировок из настроек
/// (`EncodingPreferences.getPreferredEncodings`).
///
/// Если настройка `preferred_encodings` не задана, записывает и возвращает
/// список по умолчанию (как Java-оригинал).
#[must_use]
pub fn preferred_encodings(preferences: &Preferences) -> Vec<String> {
    if let Some(list) = preferences.get_list(MuPreference::PreferredEncodings, ",") {
        return list.to_vec();
    }
    let defaults = default_preferred_encodings();
    let _ = preferences.set_list(MuPreference::PreferredEncodings, &defaults, ",");
    defaults
}

/// Записывает список предпочтительных кодировок в настройки
/// (`EncodingPreferences.setPreferredEncodings`).
pub fn set_preferred_encodings(preferences: &Preferences, encodings: &[String]) -> bool {
    preferences.set_list(MuPreference::PreferredEncodings, encodings, ",")
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_testkit::TempDir;

    fn preferences() -> (TempDir, Preferences) {
        let dir = TempDir::new("encoding-prefs").expect("tempdir");
        let preferences = Preferences::new(dir.path().join("preferences.xml")).expect("prefs");
        (dir, preferences)
    }

    #[test]
    fn default_preferred_encodings__all_supported__matches_java_defaults() {
        assert_eq!(default_preferred_encodings(), DEFAULT_PREFERRED_ENCODINGS);
    }

    #[test]
    fn filter_supported__mixed_names__keeps_supported_only() {
        assert_eq!(
            filter_supported(["UTF-8", "NO-SUCH", "KOI8-R", ""]),
            vec!["UTF-8".to_owned(), "KOI8-R".to_owned()]
        );
    }

    #[test]
    fn preferred_encodings__unset__writes_and_returns_defaults() {
        let (_dir, prefs) = preferences();
        assert_eq!(prefs.get_list(MuPreference::PreferredEncodings, ","), None);
        let list = preferred_encodings(&prefs);
        assert_eq!(list, DEFAULT_PREFERRED_ENCODINGS);
        assert_eq!(
            prefs.get_string(MuPreference::PreferredEncodings),
            Some(DEFAULT_PREFERRED_ENCODINGS.join(","))
        );
        assert_eq!(preferred_encodings(&prefs), list);
    }

    #[test]
    fn set_preferred_encodings__roundtrip_and_empty_list() {
        let (_dir, prefs) = preferences();
        let custom = vec!["KOI8-R".to_owned(), "UTF-8".to_owned()];
        assert!(set_preferred_encodings(&prefs, &custom));
        assert_eq!(preferred_encodings(&prefs), custom);
        // Пустой список стирает переменную (как Configuration.setVariable("")),
        // поэтому следующее чтение снова записывает умолчания.
        let empty: Vec<String> = Vec::new();
        assert!(set_preferred_encodings(&prefs, &empty));
        assert_eq!(prefs.get_string(MuPreference::PreferredEncodings), None);
        assert_eq!(preferred_encodings(&prefs), DEFAULT_PREFERRED_ENCODINGS);
        // Пустой список из разделителя "," без элементов читается как Some(empty).
        assert!(prefs.set_string(MuPreference::PreferredEncodings, ","));
        assert_eq!(preferred_encodings(&prefs), empty);
    }
}
