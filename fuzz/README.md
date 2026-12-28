# Fuzz-цели `mc-conf` и `mc-vfs`

Парсеры XML/property-формата и разбор URL/путей (`FileURL`, `url_codec`, `DefaultPathCanonizer`). Запуск (нужен nightly-тулчейн и `cargo-fuzz`):

```bash
cargo install cargo-fuzz
cargo +nightly fuzz run xml_reader
cargo +nightly fuzz run properties_reader
cargo +nightly fuzz run file_url
```

Каталог исключён из workspace (`exclude = ["fuzz"]` в корневом `Cargo.toml`).
Быстрая проверка отсутствия паник на произвольных входах также идёт в
`cargo test -p mc-conf` (`tests/fuzz_robustness.rs`, proptest).
