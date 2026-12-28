//! Тестовые хелперы для крейтов mucommander-rs.
//!
//! Содержит то, что нужно уже на этапе 0.3: временные каталоги, детерминированные
//! байтовые данные и доступ к golden-фикстурам из `docs/fixtures/`. Трейт-моки
//! файловых систем/часов и мок-серверы протоколов появятся вместе с самими
//! интерфейсами (фазы 4, 6, 8), а не заранее.
#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Временный каталог, удаляемый вместе с содержимым при выходе из области видимости.
#[derive(Debug)]
pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    /// Создаёт уникальный временный каталог в `std::env::temp_dir()`.
    ///
    /// `prefix` попадает в имя каталога как есть; предполагается короткая строка
    /// без разделителей пути (например, имя теста).
    pub fn new(prefix: &str) -> io::Result<Self> {
        let nanos =
            SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |duration| duration.as_nanos());
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir()
            .join(format!("mc-testkit-{prefix}-{}-{nanos}-{id}", std::process::id()));
        fs::create_dir(&path)?;
        Ok(Self { path })
    }

    /// Возвращает путь к временному каталогу.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Генерирует `len` детерминированных байт по seed (LCG).
///
/// Одинаковый `seed` и `len` всегда дают одинаковый результат на любой платформе;
/// подходит для файлов-фикстур, где не важна криптостойкость.
#[must_use]
pub fn deterministic_bytes(seed: u64, len: usize) -> Vec<u8> {
    let mut state = seed;
    let mut out = Vec::with_capacity(len);
    for _ in 0..len {
        state =
            state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        let [byte, ..] = (state >> 56).to_le_bytes();
        out.push(byte);
    }
    out
}

/// Возвращает путь к каталогу `docs/fixtures` в корне workspace.
#[must_use]
pub fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/fixtures")
}

/// Возвращает путь к файлу фикстуры по пути относительно `docs/fixtures`.
#[must_use]
pub fn fixture_path(relative: &str) -> PathBuf {
    fixtures_dir().join(relative)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_dir__new__creates_unique_directories_and_removes_on_drop() {
        let first = TempDir::new("unique").expect("temp dir");
        let second = TempDir::new("unique").expect("temp dir");
        assert!(first.path().is_dir());
        assert!(second.path().is_dir());
        assert_ne!(first.path(), second.path());

        let first_path = first.path().to_path_buf();
        let second_path = second.path().to_path_buf();
        fs::write(first.path().join("file.txt"), b"data").expect("write temp file");
        drop(first);
        assert!(!first_path.exists());
        assert!(second_path.exists());
    }

    #[test]
    fn deterministic_bytes__same_seed__returns_identical_bytes() {
        assert_eq!(deterministic_bytes(42, 16), deterministic_bytes(42, 16));
        assert_eq!(deterministic_bytes(0, 8), [20, 26, 154, 102, 98, 143, 20, 91]);
        assert_ne!(deterministic_bytes(42, 16), deterministic_bytes(43, 16));
        assert_eq!(deterministic_bytes(1, 0), Vec::<u8>::new());
    }

    #[test]
    fn fixture_path__listing_tree__points_to_existing_fixture() {
        let path = fixture_path("listing/tree.tsv");
        assert!(path.is_file(), "missing fixture: {}", path.display());
        assert!(fixtures_dir().ends_with("docs/fixtures"));
    }
}
