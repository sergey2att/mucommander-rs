# Fuzz-цели `mc-conf`, `mc-vfs` и `mc-archive`

Парсеры XML/property-формата и разбор URL/путей (`FileURL`, `url_codec`, `DefaultPathCanonizer`), а также путевые утилиты VFS
и разбор локации `LocalFile` (цель `vfs_paths`), а также безопасность путей архивных записей
`sanitize_entry_path`/`validate_symlink_target` (цель `archive_paths`) и чтение форматов
zip/tar/gzip/bzip2/xz/iso/ar/cpio/rpm/lst (цель `archive_formats`). Запуск (нужен nightly-тулчейн и `cargo-fuzz`):

```bash
cargo install cargo-fuzz
cargo +nightly fuzz run xml_reader
cargo +nightly fuzz run properties_reader
cargo +nightly fuzz run file_url
cargo +nightly fuzz run vfs_paths
cargo +nightly fuzz run archive_paths
cargo +nightly fuzz run archive_formats
```

Каталог исключён из workspace (`exclude = ["fuzz"]` в корневом `Cargo.toml`).
Быстрая проверка отсутствия паник на произвольных входах также идёт в
`cargo test -p mc-conf` (`tests/fuzz_robustness.rs`, proptest).
