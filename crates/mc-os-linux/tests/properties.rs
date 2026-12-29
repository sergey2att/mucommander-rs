//! Property-based проверки парсеров `mc-os-linux`: `.desktop` и
//! `user-dirs.dirs` не паникуют на произвольных входах.
#![forbid(unsafe_code)]
#![allow(non_snake_case)]

use std::path::Path;

use mc_os_linux::{UserDirs, parse_desktop_entry};
use proptest::prelude::*;

proptest! {
    #[test]
    fn parse_desktop_entry__arbitrary_text__never_panics_and_exec_is_safe(
        text in ".*",
        target in proptest::option::of("[a-zA-Z0-9_./ -]{0,40}"),
        mime in "[a-z0-9/+.-]{0,30}",
    ) {
        let entry = parse_desktop_entry(&text);
        let _ = entry.is_application();
        let _ = entry.is_visible();
        let _ = entry.supports_mime(&mime);
        let target_path = target.as_deref().map(Path::new);
        if let Some(tokens) = entry.exec_tokens(target_path) {
            prop_assert!(!tokens.is_empty());
        }
    }

    #[test]
    fn user_dirs_parse__arbitrary_text__paths_are_absolute(
        text in ".*",
        home in "/[a-zA-Z0-9_./-]{1,30}",
    ) {
        let home = Path::new(&home);
        let dirs = UserDirs::parse(&text, home);
        for key in [
            "XDG_DESKTOP_DIR",
            "XDG_DOCUMENTS_DIR",
            "XDG_DOWNLOAD_DIR",
            "XDG_MUSIC_DIR",
            "XDG_PICTURES_DIR",
            "XDG_VIDEOS_DIR",
            "XDG_PUBLICSHARE_DIR",
            "XDG_TEMPLATES_DIR",
        ] {
            if let Some(path) = dirs.get(key) {
                prop_assert!(path.is_absolute());
            }
        }
        for path in [
            dirs.desktop_dir(home),
            dirs.documents_dir(home),
            dirs.download_dir(home),
            dirs.music_dir(home),
            dirs.pictures_dir(home),
            dirs.videos_dir(home),
            dirs.public_share_dir(home),
            dirs.templates_dir(home),
        ] {
            prop_assert!(path.is_absolute());
        }
    }
}
