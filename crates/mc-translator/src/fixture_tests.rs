//! Golden-фикстуры `mc-translator` (этап 8.3): `docs/fixtures/localization/*`.

use std::fs;

use mc_testkit::fixture_path;

use crate::locale::Locale;
use crate::service::{TranslationService, TranslationServiceProvider, Translator};

fn fixture_rows(relative: &str) -> Vec<Vec<String>> {
    let text = fs::read_to_string(fixture_path(relative)).expect("read fixture");
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .skip(1)
        .map(|line| line.split('\t').map(str::to_owned).collect())
        .collect()
}

fn unescape_field(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('\\') | None => out.push('\\'),
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
        }
    }
    out
}

fn translator(locale_tag: &str) -> Translator {
    let provider =
        TranslationServiceProvider::new(&Locale::for_language_tag(locale_tag)).expect("provider");
    provider.translator().clone()
}

#[test]
fn available_languages_fixture__sorted_java_tags__match() {
    let rows = fixture_rows("localization/available_languages.tsv");
    let mut expected: Vec<String> = rows.iter().map(|row| row[0].clone()).collect();
    expected.sort();
    let mut actual: Vec<String> = TranslationServiceProvider::new(&Locale::english())
        .expect("provider")
        .available_languages()
        .iter()
        .map(|locale| locale.tag().to_owned())
        .collect();
    actual.sort();
    assert_eq!(actual, expected);
}

#[test]
fn language_names_fixture__languages_bundle__matches() {
    let rows = fixture_rows("localization/language_names.tsv");
    let provider = TranslationServiceProvider::new(&Locale::english()).expect("provider");
    for row in rows {
        let key = &row[0];
        let expected = unescape_field(&row[1]);
        assert_eq!(
            provider.languages_bundle().get(key),
            Some(expected.as_str()),
            "language name {key}"
        );
        assert_eq!(provider.translator().get(key), expected, "Translator.get({key})");
    }
}

#[test]
fn strings_fixture__rendered_dictionary__matches_java() {
    for locale_tag in ["en", "ru", "de"] {
        let rows = fixture_rows(&format!("localization/strings_{locale_tag}.tsv"));
        assert!(rows.len() > 900, "unexpected fixture size for {locale_tag}");
        let translator = translator(locale_tag);
        for row in rows {
            let key = &row[0];
            let expected = unescape_field(&row[1]);
            assert_eq!(translator.get(key), expected, "locale={locale_tag} key={key}");
        }
    }
}

#[test]
fn format_fixture__params_variables_and_missing_keys__match_java() {
    for locale_tag in ["en", "ru", "de"] {
        let rows = fixture_rows(&format!("localization/format_{locale_tag}.tsv"));
        assert_eq!(rows.len(), 11, "unexpected fixture size for {locale_tag}");
        let translator = translator(locale_tag);
        for row in rows {
            let case_id = &row[0];
            let key = &row[1];
            let params: Vec<String> = if row[2] == "-" {
                Vec::new()
            } else {
                unescape_field(&row[2]).split('|').map(str::to_owned).collect()
            };
            let param_refs: Vec<&str> = params.iter().map(String::as_str).collect();
            let expected = unescape_field(&row[3]);
            assert_eq!(
                translator.get_with_params(key, &param_refs),
                expected,
                "locale={locale_tag} case={case_id} key={key}"
            );
        }
    }
}
