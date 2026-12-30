//! Иконки файлов: порт `ui/icon/IconManager.java`,
//! `CustomFileIconProvider.java` и `FileIcons.java` (Java-оригинал, коммит
//! `cb3d4df`).
//!
//! Набор иконок `images/file` встроен в бинарь (`assets/file/*.png` сняты из
//! `mucommander-core/src/main/resources/images/file`): имена, соответствие
//! расширений и правила выбора иконки перенесены из
//! `CustomFileIconProvider`. Декодирование PNG — через `image` (уже в дереве
//! зависимостей `eframe`), текстуры кэшируются на сессию [`IconCache`].
//!
//! Отличия от Java (подробности — `docs/BACKLOG.md`):
//!
//! - системные иконки ОС (`getSystemFileIcon`/`SystemIconsPolicy`) не
//!   поддерживаются — платформенные провайдеры иконок относятся к 11.27, а
//!   политика `file_table.use_system_file_icons` пока не влияет на выбор;
//! - поиск закладки по URL (`BookmarkManager.isBookmark`) появится вместе с
//!   закладками (11.17);
//! - симлинк рисуется композитом «иконка цели + `link.png`», масштаб задаётся
//!   значением `file_table.icon_scale` (`FileIcons.setScaleFactor`).

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};

use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use mc_vfs::{FileHandle, FileStat};

use crate::vfs::is_local;

/// Базовая ширина и высота иконки при масштабе 1
/// (`FileIcons.BASE_ICON_DIMENSION`).
pub const BASE_ICON_DIMENSION: u32 = 16;

/// Иконка каталога (`CustomFileIconProvider.FOLDER_ICON_NAME`).
pub const FOLDER_ICON: &str = "folder.png";
/// Иконка файла без известного расширения (`FILE_ICON_NAME`).
pub const FILE_ICON: &str = "file.png";
/// Иконка поддерживаемого архива (`ARCHIVE_ICON_NAME`).
pub const ARCHIVE_ICON: &str = "archive_supported.png";
/// Иконка строки `..` (`PARENT_FOLDER_ICON_NAME`).
pub const PARENT_FOLDER_ICON: &str = "parent.png";
/// Полупрозрачная иконка ссылки поверх иконки цели (`SYMLINK_ICON_NAME`).
pub const SYMLINK_OVERLAY_ICON: &str = "link.png";
/// Иконка приложений macOS (`MAC_OS_APP_ICON_NAME`).
pub const MAC_OS_APP_ICON: &str = "executable_osx.png";
/// Иконка корня удалённой локации (`NETWORK_ICON_NAME`).
pub const NETWORK_ICON: &str = "network.png";
/// Иконка недоступного файла (`DISCONNECTED_ICON_NAME`).
pub const DISCONNECTED_ICON: &str = "disconnect.png";
/// Кнопка закрытия вкладки (`FileTableTabHeader.CLOSE_ICON_NAME`).
pub const CLOSE_ICON: &str = "close.png";
/// Кнопка закрытия вкладки под курсором (`CLOSE_ROLLOVER_ICON_NAME`).
pub const CLOSE_ROLLOVER_ICON: &str = "close_rollover.png";
/// Иконка заблокированной вкладки (`FileTableTabHeader.LOCKED_ICON_NAME`).
pub const LOCK_ICON: &str = "lock.png";

/// Встроенные PNG-иконки набора `images/file`.
const ICON_ASSETS: &[(&str, &[u8])] = &[
    ("archive_supported.png", include_bytes!("../assets/file/archive_supported.png")),
    ("archive_unsupported.png", include_bytes!("../assets/file/archive_unsupported.png")),
    ("audio.png", include_bytes!("../assets/file/audio.png")),
    ("cd_image.png", include_bytes!("../assets/file/cd_image.png")),
    ("certificate.png", include_bytes!("../assets/file/certificate.png")),
    ("configuration.png", include_bytes!("../assets/file/configuration.png")),
    ("database.png", include_bytes!("../assets/file/database.png")),
    ("disconnect.png", include_bytes!("../assets/file/disconnect.png")),
    ("executable_osx.png", include_bytes!("../assets/file/executable_osx.png")),
    ("executable_windows.png", include_bytes!("../assets/file/executable_windows.png")),
    ("feed.png", include_bytes!("../assets/file/feed.png")),
    ("file.png", include_bytes!("../assets/file/file.png")),
    ("folder.png", include_bytes!("../assets/file/folder.png")),
    ("font.png", include_bytes!("../assets/file/font.png")),
    ("font_truetype.png", include_bytes!("../assets/file/font_truetype.png")),
    ("image_bitmap.png", include_bytes!("../assets/file/image_bitmap.png")),
    ("image_vector.png", include_bytes!("../assets/file/image_vector.png")),
    ("library.png", include_bytes!("../assets/file/library.png")),
    ("link.png", include_bytes!("../assets/file/link.png")),
    ("linux.png", include_bytes!("../assets/file/linux.png")),
    ("macromedia_actionscript.png", include_bytes!("../assets/file/macromedia_actionscript.png")),
    ("macromedia_flash.png", include_bytes!("../assets/file/macromedia_flash.png")),
    ("macromedia_freehand.png", include_bytes!("../assets/file/macromedia_freehand.png")),
    ("ms_excel.png", include_bytes!("../assets/file/ms_excel.png")),
    ("ms_powerpoint.png", include_bytes!("../assets/file/ms_powerpoint.png")),
    ("ms_visualstudio.png", include_bytes!("../assets/file/ms_visualstudio.png")),
    ("ms_windows_shortcut.png", include_bytes!("../assets/file/ms_windows_shortcut.png")),
    ("ms_word.png", include_bytes!("../assets/file/ms_word.png")),
    ("network.png", include_bytes!("../assets/file/network.png")),
    ("parent.png", include_bytes!("../assets/file/parent.png")),
    ("pdf.png", include_bytes!("../assets/file/pdf.png")),
    ("source.png", include_bytes!("../assets/file/source.png")),
    ("source_c.png", include_bytes!("../assets/file/source_c.png")),
    ("source_c_header.png", include_bytes!("../assets/file/source_c_header.png")),
    ("source_cplusplus.png", include_bytes!("../assets/file/source_cplusplus.png")),
    ("source_csharp.png", include_bytes!("../assets/file/source_csharp.png")),
    ("source_java.png", include_bytes!("../assets/file/source_java.png")),
    ("source_php.png", include_bytes!("../assets/file/source_php.png")),
    ("source_ruby.png", include_bytes!("../assets/file/source_ruby.png")),
    ("source_web.png", include_bytes!("../assets/file/source_web.png")),
    ("source_xml.png", include_bytes!("../assets/file/source_xml.png")),
    ("text.png", include_bytes!("../assets/file/text.png")),
    ("vcard.png", include_bytes!("../assets/file/vcard.png")),
    ("video.png", include_bytes!("../assets/file/video.png")),
];

/// Встроенные PNG-иконки набора `images/action` (кнопки панелей инструментов).
const ACTION_ASSETS: &[(&str, &[u8])] = &[
    ("AddBookmark.png", include_bytes!("../assets/action/AddBookmark.png")),
    ("CloseWindow.png", include_bytes!("../assets/action/CloseWindow.png")),
    ("ConnectToServer.png", include_bytes!("../assets/action/ConnectToServer.png")),
    ("Copy.png", include_bytes!("../assets/action/Copy.png")),
    ("Delete.png", include_bytes!("../assets/action/Delete.png")),
    ("Edit.png", include_bytes!("../assets/action/Edit.png")),
    ("EditBookmarks.png", include_bytes!("../assets/action/EditBookmarks.png")),
    ("EditCredentials.png", include_bytes!("../assets/action/EditCredentials.png")),
    ("Email.png", include_bytes!("../assets/action/Email.png")),
    ("Find.png", include_bytes!("../assets/action/Find.png")),
    ("GoBack.png", include_bytes!("../assets/action/GoBack.png")),
    ("GoForward.png", include_bytes!("../assets/action/GoForward.png")),
    ("GoToHome.png", include_bytes!("../assets/action/GoToHome.png")),
    ("GoToParent.png", include_bytes!("../assets/action/GoToParent.png")),
    ("LocalCopy.png", include_bytes!("../assets/action/LocalCopy.png")),
    ("MarkGroup.png", include_bytes!("../assets/action/MarkGroup.png")),
    ("Mkdir.png", include_bytes!("../assets/action/Mkdir.png")),
    ("Mkfile.png", include_bytes!("../assets/action/Mkfile.png")),
    ("Move.png", include_bytes!("../assets/action/Move.png")),
    ("NewTab.png", include_bytes!("../assets/action/NewTab.png")),
    ("NewWindow.png", include_bytes!("../assets/action/NewWindow.png")),
    ("Pack.png", include_bytes!("../assets/action/Pack.png")),
    ("PermanentDelete.png", include_bytes!("../assets/action/PermanentDelete.png")),
    ("Refresh.png", include_bytes!("../assets/action/Refresh.png")),
    ("Rename.png", include_bytes!("../assets/action/Rename.png")),
    ("ReportBug.png", include_bytes!("../assets/action/ReportBug.png")),
    ("RevealInDesktop.png", include_bytes!("../assets/action/RevealInDesktop.png")),
    ("RunCommand.png", include_bytes!("../assets/action/RunCommand.png")),
    ("SetSameFolder.png", include_bytes!("../assets/action/SetSameFolder.png")),
    ("ShowFileProperties.png", include_bytes!("../assets/action/ShowFileProperties.png")),
    ("ShowPreferences.png", include_bytes!("../assets/action/ShowPreferences.png")),
    ("ShowServerConnections.png", include_bytes!("../assets/action/ShowServerConnections.png")),
    ("Stop.png", include_bytes!("../assets/action/Stop.png")),
    ("SwapFolders.png", include_bytes!("../assets/action/SwapFolders.png")),
    ("ToggleTerminal.png", include_bytes!("../assets/action/ToggleTerminal.png")),
    ("UnmarkGroup.png", include_bytes!("../assets/action/UnmarkGroup.png")),
    ("Unpack.png", include_bytes!("../assets/action/Unpack.png")),
    ("View.png", include_bytes!("../assets/action/View.png")),
];

/// Встроенные PNG-иконки набора `images/common` (стрелки, «ещё», справка).
const COMMON_ASSETS: &[(&str, &[u8])] = &[
    ("arrow_down.png", include_bytes!("../assets/common/arrow_down.png")),
    ("arrow_right.png", include_bytes!("../assets/common/arrow_right.png")),
    ("arrow_up.png", include_bytes!("../assets/common/arrow_up.png")),
    ("close.png", include_bytes!("../assets/common/close.png")),
    ("close_rollover.png", include_bytes!("../assets/common/close_rollover.png")),
    ("help.png", include_bytes!("../assets/common/help.png")),
    ("lock.png", include_bytes!("../assets/common/lock.png")),
    ("more.png", include_bytes!("../assets/common/more.png")),
];

/// Соответствие расширений иконкам (`CustomFileIconProvider.ICON_EXTENSIONS`).
///
/// Порядок строк повторяет Java-таблицу: при повторе расширения (`rss` есть
/// и у `feed.png`, и у `source_xml.png`) побеждает последняя запись — как в
/// `Hashtable.put` оригинала.
const ICON_EXTENSIONS: &[(&str, &[&str])] = &[
    (
        "archive_unsupported.png",
        &[
            "7z", "ace", "arj", "bin", "bz", "cab", "dmg", "hqx", "ipk", "lha", "lzh", "lzx",
            "msi", "mpkg", "pak", "pkg", "pq6", "rar", "rk", "rz", "sea", "sit", "sitx", "sqx",
            "z", "zoo",
        ],
    ),
    (
        "audio.png",
        &[
            "aac", "aif", "aiff", "aifc", "amr", "ape", "au", "cda", "mp3", "mpa", "mp2", "mpc",
            "m3u", "m4a", "m4b", "m4p", "nap", "ogg", "pls", "ra", "ram", "wav", "wave", "flac",
            "wma", "mid", "midi", "smf", "mod", "mtm", "xm", "s3m", "mka",
        ],
    ),
    ("cd_image.png", &["iso", "nrg"]),
    ("certificate.png", &["cer", "crt", "key"]),
    ("configuration.png", &["cnf", "conf", "config", "inf", "ini", "pif", "prefs", "prf"]),
    (
        "database.png",
        &[
            "myi", "myd", "frm", "sql", "sqc", "sqr", "mdb", "mde", "mdn", "mdt", "accdb", "accde",
            "accdr", "accdt",
        ],
    ),
    ("executable_windows.png", &["bat", "com", "exe"]),
    ("feed.png", &["rdf"]),
    (
        "source_xml.png",
        &[
            "rss", "xml", "dtd", "xfd", "xfdl", "xmap", "xmi", "xsc", "xsd", "xsl", "xslt", "xtd",
            "xul", "jnlp", "plist",
        ],
    ),
    ("font.png", &["fnt", "fon", "otf"]),
    ("font_truetype.png", &["ttc", "ttf"]),
    (
        "image_bitmap.png",
        &[
            "exif", "ico", "gif", "j2k", "jpg", "jpeg", "jpg2", "jp2", "bmp", "iff", "mng", "pcd",
            "pic", "pict", "png", "psd", "psp", "pbm", "pgm", "ppm", "raw", "tga", "tiff", "tif",
            "wbmp", "xbm", "xcf", "xpm",
        ],
    ),
    (
        "image_vector.png",
        &["ai", "cgm", "dpx", "dxf", "eps", "emf", "ps", "svg", "svgz", "wmf", "xar"],
    ),
    ("library.png", &["dylib", "la", "o", "so"]),
    ("linux.png", &["deb", "rpm"]),
    ("macromedia_actionscript.png", &["as"]),
    ("macromedia_flash.png", &["swf", "swd", "swa", "swc", "fla", "flv", "flp", "jsfl"]),
    ("macromedia_freehand.png", &["fh", "fhd"]),
    (
        "ms_excel.png",
        &[
            "xls", "xla", "xlb", "xlc", "xld", "xlk", "xll", "xlm", "xlr", "xlt", "xlv", "xlw",
            "xlshtml", "xlsmhtml", "xlthtml", "xlsx", "xltx", "xlsm", "xltm", "xlam", "xlsb",
        ],
    ),
    (
        "ms_word.png",
        &[
            "doc", "wbk", "wiz", "wpg", "wpk", "wpm", "wpt", "wrs", "wwl", "docx", "dotx", "docm",
            "dotm",
        ],
    ),
    (
        "ms_powerpoint.png",
        &[
            "pcb", "pot", "ppa", "ppi", "pps", "ppt", "pwz", "pptx", "potx", "ppsx", "pptm",
            "potm", "ppsm",
        ],
    ),
    (
        "ms_visualstudio.png",
        &[
            "atp", "dbp", "hxc", "ncb", "pch", "pdb", "sln", "suo", "srf", "vaf", "vam", "vbg",
            "vbp", "vbproj", "vcproj", "vdp", "vdproj", "vip", "vmx", "vsdir", "vsmacros",
            "vsmproj", "vup",
        ],
    ),
    ("ms_windows_shortcut.png", &["lnk"]),
    ("pdf.png", &["pdf"]),
    (
        "source.png",
        &[
            "asm", "asp", "bas", "bcp", "cbl", "cob", "f", "fpp", "inc", "js", "lsp", "m4", "pas",
            "pl", "py", "src", "vb", "vbe", "vbs", "x", "awk", "csh", "esh", "sh", "ksh", "ws",
            "wsf",
        ],
    ),
    ("source_c.png", &["c", "cc"]),
    ("source_c_header.png", &["h", "hh", "hhh"]),
    ("source_cplusplus.png", &["cpp", "c++"]),
    ("source_csharp.png", &["c#=", "cs"]),
    ("source_java.png", &["java", "jsp"]),
    ("source_php.png", &["php", "php3", "php4", "php5", "phtm", "phtml"]),
    ("source_ruby.png", &["rb", "rbx", "rhtml"]),
    (
        "source_web.png",
        &[
            "html", "htm", "xhtml", "wml", "wmlc", "wmls", "wmlsc", "hdml", "xhdml", "chtml",
            "vrml", "torrent", "url", "css",
        ],
    ),
    (
        "text.png",
        &[
            "1st", "ans", "asc", "ascii", "diz", "err", "faq", "latex", "log", "man", "msg", "nfo",
            "readme", "rtf", "sig", "tex", "text", "txt",
        ],
    ),
    ("vcard.png", &["vcf"]),
    (
        "video.png",
        &[
            "3g2", "3gp", "3gp2", "3gpp", "asf", "asx", "avi", "dir", "dv", "dxr", "m1v", "m4e",
            "m4u", "moov", "mov", "movie", "mp4", "mpe", "mpeg", "mpg", "mpv2", "qt", "rm", "rmvb",
            "rts", "vob", "wmv", "divx", "mkv",
        ],
    ),
];

/// Карта «расширение → имя иконки», построенная по [`ICON_EXTENSIONS`].
static EXTENSION_ICONS: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
    let mut map = HashMap::new();
    for (icon, extensions) in ICON_EXTENSIONS {
        for extension in *extensions {
            map.insert(*extension, *icon);
        }
    }
    map
});

/// Раскодированные и масштабированные иконки: `(имя, сторона в пикселях)`.
static DECODED_ICONS: LazyLock<Mutex<HashMap<(&'static str, u32), ColorImage>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Иконка файла: имя из набора `images/file` и признак символической ссылки
/// (поверх иконки цели рисуется `link.png`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileIcon {
    /// Имя файла иконки из `images/file`.
    pub name: &'static str,
    /// Наложить ли поверх иконку символической ссылки.
    pub symlink: bool,
}

impl FileIcon {
    /// Иконка строки `..` (`FileTableCellRenderer`: `parent.png`).
    pub const PARENT: Self = Self { name: PARENT_FOLDER_ICON, symlink: false };
}

/// Иконка для расширения `extension` (`CustomFileIconProvider.extensionMap`);
/// расширение сравнивается без учёта регистра.
#[must_use]
pub fn icon_for_extension(extension: &str) -> Option<&'static str> {
    EXTENSION_ICONS.get(extension.to_ascii_lowercase().as_str()).copied()
}

/// Монохромная ли иконка из набора `images/common` (белый силуэт,
/// тонируется цветом текста темы: стрелки, «ещё», справка).
#[must_use]
pub fn is_monochrome_icon(name: &str) -> bool {
    COMMON_ASSETS.iter().any(|(file, _)| *file == name)
}

/// Имя иконки действия из набора `images/action` (`ActionDescriptor` с
/// `@NoIcon` иконки не имеют); `None`, если ресурса нет.
#[must_use]
pub fn action_icon_name(action_id: &str) -> Option<&'static str> {
    ACTION_ASSETS
        .iter()
        .find(|(file, _)| file.strip_suffix(".png") == Some(action_id))
        .map(|(file, _)| *file)
}

/// Иконка файла (`FileIcons.getFileIcon` + `CustomFileIconProvider.getFileIcon`).
///
/// `is_parent` — строка `..` (в Java её иконку подставляет рендерер таблицы,
/// а не провайдер). Ссылки разыменовываются как в оригинале
/// (`getCanonicalFile`), а поверх иконки цели рисуется `link.png`.
#[must_use]
pub fn file_icon(file: &FileHandle, stat: &FileStat, is_parent: bool) -> FileIcon {
    if is_parent {
        return FileIcon::PARENT;
    }
    if stat.is_symlink {
        if let Ok(target) = file.canonical_file() {
            let target_stat = FileStat::of(&*target);
            return FileIcon { name: custom_icon(&target, &target_stat), symlink: true };
        }
        return FileIcon { name: custom_icon(file, stat), symlink: true };
    }
    FileIcon { name: custom_icon(file, stat), symlink: false }
}

/// Икона по типу и расширению файла (`CustomFileIconProvider.getFileIcon` без
/// закладок и композита ссылки).
fn custom_icon(file: &FileHandle, stat: &FileStat) -> &'static str {
    if !stat.exists {
        return DISCONNECTED_ICON;
    }
    // Особый значок для корня удалённой (не локальной) локации.
    if !is_local(file.url()) && file.is_root() {
        return NETWORK_ICON;
    }
    let extension = file.extension();
    if stat.is_directory {
        // Приложения macOS — каталоги с расширением `.app`.
        if extension == Some("app") { MAC_OS_APP_ICON } else { FOLDER_ICON }
    } else if file.is_archive() {
        // `is_browsable` без повторного `is_directory`: каталог уже отсеян по
        // снимку `FileStat`, лишний `stat` на каждой строке не нужен.
        ARCHIVE_ICON
    } else {
        extension.and_then(icon_for_extension).unwrap_or(FILE_ICON)
    }
}

/// Размер иконки в пикселях для масштаба `scale_factor`
/// (`FileIcons.setScaleFactor`: `(int)(16 * factor)`, не меньше 1).
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
pub fn icon_dimension(scale_factor: f32) -> u32 {
    if !scale_factor.is_finite() || scale_factor <= 0.0 {
        return BASE_ICON_DIMENSION;
    }
    let dimension = (BASE_ICON_DIMENSION as f32 * scale_factor) as u32;
    dimension.max(1)
}

/// Загрузить (и закэшировать) `ColorImage` иконки `name` со стороной `size`.
fn scaled_icon(name: &'static str, size: u32) -> Option<ColorImage> {
    if let Some(image) =
        DECODED_ICONS.lock().unwrap_or_else(PoisonError::into_inner).get(&(name, size))
    {
        return Some(image.clone());
    }
    let bytes = ICON_ASSETS
        .iter()
        .chain(ACTION_ASSETS.iter())
        .chain(COMMON_ASSETS.iter())
        .find(|(file, _)| *file == name)?
        .1;
    let decoded = image::load_from_memory(bytes).ok()?.to_rgba8();
    let image = if decoded.width() == size && decoded.height() == size {
        ColorImage::from_rgba_unmultiplied([size as usize, size as usize], decoded.as_raw())
    } else {
        // High-res ассеты (например `parent.png`) уменьшаем сглаженно, остальные
        // 16-пиксельные — билинейное увеличение.
        let filter = if decoded.width() > size {
            image::imageops::FilterType::Lanczos3
        } else {
            image::imageops::FilterType::Triangle
        };
        let resized = image::imageops::resize(&decoded, size, size, filter);
        ColorImage::from_rgba_unmultiplied([size as usize, size as usize], resized.as_raw())
    };
    DECODED_ICONS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert((name, size), image.clone());
    Some(image)
}

/// Кэш текстур иконок для одного `egui::Context` (`IconManager.caches`).
#[derive(Default)]
pub struct IconCache {
    textures: HashMap<(&'static str, u32), TextureHandle>,
}

impl IconCache {
    /// Создать пустой кэш.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Текстура иконки `name` со стороной `size` пикселей; `None`, если иконки
    /// нет в наборе или PNG не декодировался.
    pub fn texture(
        &mut self,
        ctx: &Context,
        name: &'static str,
        size: u32,
    ) -> Option<TextureHandle> {
        if let Some(texture) = self.textures.get(&(name, size)) {
            return Some(texture.clone());
        }
        let image = scaled_icon(name, size)?;
        let texture =
            ctx.load_texture(format!("mc-icon:{name}:{size}"), image, TextureOptions::LINEAR);
        self.textures.insert((name, size), texture.clone());
        Some(texture)
    }

    /// Сколько текстур иконок уже загружено в кэш.
    #[must_use]
    pub fn texture_len(&self) -> usize {
        self.textures.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_testkit::TempDir;
    use mc_vfs::FileUrl;

    use crate::vfs::Vfs;

    fn vfs_file(vfs: &Vfs, path: &str) -> FileHandle {
        let url: FileUrl = vfs.parse(path).expect("url");
        vfs.file(&url).expect("file")
    }

    #[test]
    fn icon_for_extension__known_and_unknown__maps_like_java() {
        assert_eq!(icon_for_extension("txt"), Some("text.png"));
        assert_eq!(icon_for_extension("TXT"), Some("text.png"));
        assert_eq!(icon_for_extension("mp3"), Some("audio.png"));
        assert_eq!(icon_for_extension("pdf"), Some("pdf.png"));
        assert_eq!(icon_for_extension("cs"), Some("source_csharp.png"));
        // В Java-таблице `rss` объявлен и у `feed.png`, и у `source_xml.png`;
        // побеждает последняя запись `Hashtable.put`.
        assert_eq!(icon_for_extension("rss"), Some("source_xml.png"));
        assert_eq!(icon_for_extension("rdf"), Some("feed.png"));
        assert_eq!(icon_for_extension("unknown-ext"), None);
        assert_eq!(icon_for_extension(""), None);
        for (icon, _) in ICON_EXTENSIONS {
            assert!(ICON_ASSETS.iter().any(|(file, _)| file == icon), "нет ассета {icon}");
        }
    }

    #[test]
    fn file_icon__local_entries__folder_extension_and_parent() {
        let dir = TempDir::new("gui-icons").expect("temp dir");
        std::fs::create_dir(dir.path().join("sub")).expect("mkdir");
        std::fs::create_dir(dir.path().join("Foo.app")).expect("mkdir");
        std::fs::write(dir.path().join("note.txt"), b"x").expect("write");
        std::fs::write(dir.path().join("data.weird"), b"x").expect("write");
        let vfs = Vfs::new();

        let folder = vfs_file(&vfs, &dir.path().join("sub").to_string_lossy());
        let stat = FileStat::of(&*folder);
        assert_eq!(
            file_icon(&folder, &stat, false),
            FileIcon { name: FOLDER_ICON, symlink: false }
        );

        let app = vfs_file(&vfs, &dir.path().join("Foo.app").to_string_lossy());
        let stat = FileStat::of(&*app);
        assert_eq!(file_icon(&app, &stat, false).name, MAC_OS_APP_ICON);

        let text = vfs_file(&vfs, &dir.path().join("note.txt").to_string_lossy());
        let stat = FileStat::of(&*text);
        assert_eq!(file_icon(&text, &stat, false).name, "text.png");

        let weird = vfs_file(&vfs, &dir.path().join("data.weird").to_string_lossy());
        let stat = FileStat::of(&*weird);
        assert_eq!(file_icon(&weird, &stat, false).name, FILE_ICON);

        let parent = vfs_file(&vfs, &dir.path().to_string_lossy());
        let stat = FileStat::of(&*parent);
        assert_eq!(file_icon(&parent, &stat, true), FileIcon::PARENT);
    }

    #[test]
    fn file_icon__symlink__target_icon_with_overlay() {
        let dir = TempDir::new("gui-icons-link").expect("temp dir");
        std::fs::write(dir.path().join("a.txt"), b"x").expect("write");
        let link = dir.path().join("link");
        #[cfg(unix)]
        std::os::unix::fs::symlink("a.txt", &link).expect("symlink");
        #[cfg(not(unix))]
        return;
        let vfs = Vfs::new();
        let file = vfs_file(&vfs, &link.to_string_lossy());
        let stat = FileStat::of(&*file);
        assert!(stat.is_symlink);
        let icon = file_icon(&file, &stat, false);
        assert!(icon.symlink);
        assert_eq!(icon.name, "text.png");
    }

    #[test]
    fn file_icon__browsable_archive__archive_icon() {
        let dir = TempDir::new("gui-icons-archive").expect("temp dir");
        let path = dir.path().join("bundle.zip");
        std::fs::write(&path, b"PK\x03\x04").expect("write");
        let vfs = Vfs::new();
        let file = vfs_file(&vfs, &path.to_string_lossy());
        let stat = FileStat::of(&*file);
        let expected = if file.is_browsable() { ARCHIVE_ICON } else { FILE_ICON };
        assert_eq!(file_icon(&file, &stat, false).name, expected);
    }

    #[test]
    fn file_icon__missing_file__disconnected_icon() {
        let dir = TempDir::new("gui-icons-missing").expect("temp dir");
        let vfs = Vfs::new();
        let file = vfs_file(&vfs, &dir.path().join("gone.txt").to_string_lossy());
        let stat = FileStat::of(&*file);
        assert!(!stat.exists);
        assert_eq!(file_icon(&file, &stat, false).name, DISCONNECTED_ICON);
    }

    #[test]
    fn icon_dimension__scales_and_defaults() {
        assert_eq!(icon_dimension(1.0), 16);
        assert_eq!(icon_dimension(1.5), 24);
        assert_eq!(icon_dimension(2.0), 32);
        assert_eq!(icon_dimension(0.0), 16);
        assert_eq!(icon_dimension(-1.0), 16);
        assert_eq!(icon_dimension(f32::NAN), 16);
        assert_eq!(icon_dimension(0.01), 1);
    }

    #[test]
    fn scaled_icon__known_and_unknown__decodes_png() {
        let image = scaled_icon(FOLDER_ICON, 16).expect("folder");
        assert_eq!(image.resolution(), [16, 16]);
        assert_eq!(scaled_icon(FOLDER_ICON, 24).expect("folder 24").resolution(), [24, 24]);
        assert!(scaled_icon("nope.png", 16).is_none());
    }

    #[test]
    fn icon_cache__texture__caches_per_size_and_handles_missing() {
        let ctx = Context::default();
        ctx.run_ui(egui::RawInput::default(), |_| {}).drop_without_applying_deltas();
        let mut cache = IconCache::new();
        let first = cache.texture(&ctx, "folder.png", 16).expect("folder");
        let again = cache.texture(&ctx, "folder.png", 16).expect("folder again");
        assert_eq!(first.id(), again.id());
        let bigger = cache.texture(&ctx, "folder.png", 24).expect("folder 24");
        assert_ne!(first.id(), bigger.id());
        assert!(cache.texture(&ctx, "missing.png", 16).is_none());
        let _ = IconCache::default();
    }
    #[test]
    fn action_icon_name__known_and_unknown__resolves_action_assets() {
        assert_eq!(action_icon_name("NewTab"), Some("NewTab.png"));
        assert_eq!(action_icon_name("ShowPreferences"), Some("ShowPreferences.png"));
        assert_eq!(action_icon_name("ToggleToolBar"), None);
        assert_eq!(action_icon_name("Missing"), None);
    }
    #[test]
    fn is_monochrome_icon__common_and_action__distinguishes_tinting() {
        assert!(is_monochrome_icon("more.png"));
        assert!(is_monochrome_icon("arrow_up.png"));
        assert!(is_monochrome_icon("help.png"));
        assert!(is_monochrome_icon(CLOSE_ICON));
        assert!(is_monochrome_icon(CLOSE_ROLLOVER_ICON));
        assert!(is_monochrome_icon(LOCK_ICON));
        assert!(!is_monochrome_icon("NewTab.png"));
        assert!(!is_monochrome_icon("missing.png"));
    }
}
