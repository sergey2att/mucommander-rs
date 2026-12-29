//! Кодировки порта muCommander — порт `mucommander-encoding` (этап 8.3).
//!
//! Крейт переносит:
//!
//! - [`charset`] — [`Charset`]: имена и алиасы кодировок, определение
//!   поддержки, декодирование/кодирование строк (включая строгий режим),
//!   `transcode`; BOM-aware `UTF-16`, точные `ISO-8859-1`/`US-ASCII`, legacy-
//!   кодировки через `encoding_rs`;
//! - [`preferences`] — [`preferred_encodings`], [`set_preferred_encodings`] и
//!   умолчания [`DEFAULT_PREFERRED_ENCODINGS`] (настройка `preferred_encodings`
//!   в `mc-prefs`, через запятую);
//! - [`listener`] — трейт [`EncodingListener`];
//! - [`menu`] — headless-модели [`EncodingMenu`] и
//!   [`PreferredEncodingsDialog`];
//! - [`select_box`] — headless-модель [`EncodingSelectBox`];
//! - [`error`] — [`CharsetError`].
//!
//! Swing-компоненты (`JMenu`, `JComboBox`, `FocusDialog`) не портируются:
//! фаза 11 (egui) использует эти модели состояния. Отличия от Java-оригинала
//! (`docs/BACKLOG.md`):
//!
//! - нет глобального `MuConfigurations`: [`Preferences`] передаётся явно;
//! - доступный набор charset'ов — WHATWG-кодировки `encoding_rs` плюс
//!   `UTF-16`/`ISO-8859-1`/`US-ASCII`, а не полный реестр JVM;
//! - `EncodingMenu`/`EncodingSelectBox` не хранят `WeakHashMap` слушателей и
//!   `DialogOwner`: слушатели — `Arc`, порядок уведомлений детерминирован;
//! - квирк Java `EncodingSelectBox.currentEncoding == null` после выбора
//!   первого пункта не воспроизводится (модель хранит фактически выбранный
//!   пункт); при `old == null` событие отправляется с `None` вместо NPE.
//!
//! [`Preferences`]: mc_prefs::Preferences
#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

pub mod charset;
pub mod error;
pub mod listener;
pub mod menu;
pub mod preferences;
pub mod select_box;

#[cfg(test)]
mod fixture_tests;

pub use charset::{Charset, available_charsets, decode, encode, transcode};
pub use error::CharsetError;
pub use listener::EncodingListener;
pub use menu::{EncodingMenu, PreferredEncodingsDialog};
pub use preferences::{
    DEFAULT_PREFERRED_ENCODINGS, default_preferred_encodings, preferred_encodings,
    set_preferred_encodings,
};
pub use select_box::EncodingSelectBox;
