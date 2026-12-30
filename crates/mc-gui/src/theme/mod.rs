//! Темы оформления каркаса приложения.
//!
//! Решение владельца (этап 11.1): собственная тема без сторонних theme-крейтов.
//! Палитры: Material Design 3 (baseline-схема, светлая/тёмная) и macOS-подобная
//! (светлая/тёмная). Применение — через `egui::Visuals`/`Style`; шрифты не
//! бандлятся (лицензия SF Pro не позволяет; выбор открытого шрифта и полная
//! стилизация виджетов — этап 11.9).

use std::sync::Arc;

use egui::{Color32, Context, Stroke, Theme as EguiTheme, ThemePreference, Visuals};

pub mod data;
pub mod manager;
pub mod xml;

pub use data::{
    SystemColors, Theme, ThemeCache, ThemeColor, ThemeData, ThemeError, ThemeFont, ThemeType,
};
pub use manager::ThemeManager;

/// Тема оформления приложения.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeKind {
    /// Material 3, светлая.
    MaterialLight,
    /// Material 3, тёмная.
    MaterialDark,
    /// macOS-подобная, светлая.
    MacOsLight,
    /// macOS-подобная, тёмная.
    MacOsDark,
}

impl ThemeKind {
    /// Все темы в порядке переключения.
    pub const ALL: [Self; 4] =
        [Self::MaterialLight, Self::MaterialDark, Self::MacOsLight, Self::MacOsDark];

    /// Отображаемое имя темы (для переключателя в статус-баре).
    pub const fn label(self) -> &'static str {
        match self {
            Self::MaterialLight => "Material light",
            Self::MaterialDark => "Material dark",
            Self::MacOsLight => "macOS light",
            Self::MacOsDark => "macOS dark",
        }
    }

    /// Тёмная ли тема.
    pub const fn is_dark(self) -> bool {
        matches!(self, Self::MaterialDark | Self::MacOsDark)
    }

    /// Следующая тема по кругу [`Self::ALL`].
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::MaterialLight => Self::MaterialDark,
            Self::MaterialDark => Self::MacOsLight,
            Self::MacOsLight => Self::MacOsDark,
            Self::MacOsDark => Self::MaterialLight,
        }
    }

    /// Палитра темы.
    pub const fn palette(self) -> Palette {
        match self {
            Self::MaterialLight => Palette {
                is_dark: false,
                window_bg: Color32::from_rgb(0xFE, 0xF7, 0xFF),
                panel_bg: Color32::from_rgb(0xFE, 0xF7, 0xFF),
                panel_alt_bg: Color32::from_rgb(0xF7, 0xF2, 0xFA),
                tab_bar_bg: Color32::from_rgb(0xF3, 0xED, 0xF7),
                tab_active_bg: Color32::from_rgb(0xE8, 0xDE, 0xF8),
                tab_inactive_bg: Color32::from_rgb(0xF3, 0xED, 0xF7),
                status_bar_bg: Color32::from_rgb(0xF3, 0xED, 0xF7),
                status_bar_text: Color32::from_rgb(0x1D, 0x1B, 0x20),
                text: Color32::from_rgb(0x1D, 0x1B, 0x20),
                text_weak: Color32::from_rgb(0x49, 0x45, 0x4F),
                accent: Color32::from_rgb(0x67, 0x50, 0xA4),
                border: Color32::from_rgb(0x79, 0x74, 0x7E),
                splitter: Color32::from_rgb(0xCA, 0xC4, 0xD0),
                splitter_hover: Color32::from_rgb(0x67, 0x50, 0xA4),
            },
            Self::MaterialDark => Palette {
                is_dark: true,
                window_bg: Color32::from_rgb(0x1B, 0x1C, 0x1F),
                panel_bg: Color32::from_rgb(0x1F, 0x20, 0x24),
                panel_alt_bg: Color32::from_rgb(0x28, 0x29, 0x2E),
                tab_bar_bg: Color32::from_rgb(0x27, 0x28, 0x2D),
                tab_active_bg: Color32::from_rgb(0x3A, 0x3B, 0x42),
                tab_inactive_bg: Color32::from_rgb(0x27, 0x28, 0x2D),
                status_bar_bg: Color32::from_rgb(0x27, 0x28, 0x2D),
                status_bar_text: Color32::from_rgb(0xE8, 0xE6, 0xEA),
                text: Color32::from_rgb(0xE8, 0xE6, 0xEA),
                text_weak: Color32::from_rgb(0xB8, 0xB5, 0xBC),
                accent: Color32::from_rgb(0xD0, 0xBC, 0xFF),
                border: Color32::from_rgb(0x5C, 0x5D, 0x64),
                splitter: Color32::from_rgb(0x3F, 0x40, 0x47),
                splitter_hover: Color32::from_rgb(0xD0, 0xBC, 0xFF),
            },
            Self::MacOsLight => Palette {
                is_dark: false,
                window_bg: Color32::from_rgb(0xEC, 0xEC, 0xEC),
                panel_bg: Color32::from_rgb(0xF5, 0xF5, 0xF5),
                panel_alt_bg: Color32::from_rgb(0xFA, 0xFA, 0xFA),
                tab_bar_bg: Color32::from_rgb(0xE1, 0xE1, 0xE1),
                tab_active_bg: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                tab_inactive_bg: Color32::from_rgb(0xE1, 0xE1, 0xE1),
                status_bar_bg: Color32::from_rgb(0xE8, 0xE8, 0xE8),
                status_bar_text: Color32::from_rgb(0x1D, 0x1D, 0x1F),
                text: Color32::from_rgb(0x1D, 0x1D, 0x1F),
                text_weak: Color32::from_rgb(0x6E, 0x6E, 0x73),
                accent: Color32::from_rgb(0x00, 0x7A, 0xFF),
                border: Color32::from_rgb(0xC8, 0xC8, 0xC8),
                splitter: Color32::from_rgb(0xC8, 0xC8, 0xC8),
                splitter_hover: Color32::from_rgb(0x00, 0x7A, 0xFF),
            },
            Self::MacOsDark => Palette {
                is_dark: true,
                window_bg: Color32::from_rgb(0x1E, 0x1E, 0x1E),
                panel_bg: Color32::from_rgb(0x25, 0x25, 0x25),
                panel_alt_bg: Color32::from_rgb(0x2C, 0x2C, 0x2C),
                tab_bar_bg: Color32::from_rgb(0x2C, 0x2C, 0x2C),
                tab_active_bg: Color32::from_rgb(0x3A, 0x3A, 0x3A),
                tab_inactive_bg: Color32::from_rgb(0x2C, 0x2C, 0x2C),
                status_bar_bg: Color32::from_rgb(0x2A, 0x2A, 0x2A),
                status_bar_text: Color32::from_rgb(0xF5, 0xF5, 0xF7),
                text: Color32::from_rgb(0xF5, 0xF5, 0xF7),
                text_weak: Color32::from_rgb(0x98, 0x98, 0x9D),
                accent: Color32::from_rgb(0x0A, 0x84, 0xFF),
                border: Color32::from_rgb(0x3F, 0x3F, 0x3F),
                splitter: Color32::from_rgb(0x3F, 0x3F, 0x3F),
                splitter_hover: Color32::from_rgb(0x0A, 0x84, 0xFF),
            },
        }
    }
}

/// Палитра темы для ручной отрисовки элементов каркаса (панели, вкладки, статус-бар).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    /// Тёмная ли палитра.
    pub is_dark: bool,
    /// Фон окна.
    pub window_bg: Color32,
    /// Фон панели.
    pub panel_bg: Color32,
    /// Альтернативный фон (поля ввода и т.п.).
    pub panel_alt_bg: Color32,
    /// Фон полосы вкладок.
    pub tab_bar_bg: Color32,
    /// Фон активной вкладки.
    pub tab_active_bg: Color32,
    /// Фон неактивной вкладки.
    pub tab_inactive_bg: Color32,
    /// Фон статус-бара.
    pub status_bar_bg: Color32,
    /// Текст статус-бара (`STATUS_BAR_FOREGROUND_COLOR`).
    pub status_bar_text: Color32,
    /// Основной текст.
    pub text: Color32,
    /// Второстепенный текст.
    pub text_weak: Color32,
    /// Акцентный цвет.
    pub accent: Color32,
    /// Рамки и разделители.
    pub border: Color32,
    /// Ручка сплиттера.
    pub splitter: Color32,
    /// Ручка сплиттера под курсором/при перетаскивании.
    pub splitter_hover: Color32,
}

impl Palette {
    /// Наложить цвета темы (`ThemeData`) на базовую палитру каркаса.
    ///
    /// Темы Java меняют панели, статус-бар и адресную строку, оставляя
    /// оформление окна/меню из Look&Feel; здесь цвета панелей и статус-бара
    /// берутся из данных темы, а каркас (меню/вкладки/сплиттер) остаётся из
    /// базовой палитры `ThemeKind`.
    #[must_use]
    pub fn with_theme(self, data: &ThemeData, system: &SystemColors) -> Self {
        use data::colors::{
            FILE_FOREGROUND_COLOR, FILE_INACTIVE_FOREGROUND_COLOR,
            FILE_TABLE_ALTERNATE_BACKGROUND_COLOR, FILE_TABLE_BACKGROUND_COLOR,
            FILE_TABLE_BORDER_COLOR, STATUS_BAR_BACKGROUND_COLOR, STATUS_BAR_FOREGROUND_COLOR,
        };
        let background = data.get_color(FILE_TABLE_BACKGROUND_COLOR, system).to_color32();
        let foreground = data.get_color(FILE_FOREGROUND_COLOR, system).to_color32();
        let alternate = data.get_color(FILE_TABLE_ALTERNATE_BACKGROUND_COLOR, system).to_color32();
        let status_bar_bg = data.get_color(STATUS_BAR_BACKGROUND_COLOR, system).to_color32();
        let status_bar_text = if data.is_color_set(STATUS_BAR_FOREGROUND_COLOR) {
            data.get_color(STATUS_BAR_FOREGROUND_COLOR, system).to_color32()
        } else {
            contrast_text(status_bar_bg)
        };
        Self {
            panel_bg: background,
            panel_alt_bg: alternate,
            status_bar_bg,
            status_bar_text,
            text: foreground,
            text_weak: data.get_color(FILE_INACTIVE_FOREGROUND_COLOR, system).to_color32(),
            border: data.get_color(FILE_TABLE_BORDER_COLOR, system).to_color32(),
            splitter: data.get_color(FILE_TABLE_BORDER_COLOR, system).to_color32(),
            ..self
        }
    }

    /// Преобразовать палитру в `egui::Visuals` для текущей темы.
    pub fn visuals(self) -> Visuals {
        let mut visuals = if self.is_dark { Visuals::dark() } else { Visuals::light() };
        visuals.dark_mode = self.is_dark;
        visuals.override_text_color = Some(self.text);
        visuals.panel_fill = self.panel_bg;
        visuals.window_fill = self.panel_bg;
        visuals.extreme_bg_color = self.panel_alt_bg;
        visuals.faint_bg_color = self.tab_inactive_bg;
        visuals.hyperlink_color = self.accent;
        visuals.selection.bg_fill = self.accent;
        visuals.selection.stroke = Stroke::new(1.0, self.text);

        visuals.widgets.noninteractive.bg_fill = self.panel_bg;
        visuals.widgets.noninteractive.weak_bg_fill = self.panel_bg;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, self.border);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, self.text);

        visuals.widgets.inactive.bg_fill = self.tab_inactive_bg;
        visuals.widgets.inactive.weak_bg_fill = self.tab_inactive_bg;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, self.border);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, self.text);

        visuals.widgets.hovered.bg_fill = self.tab_active_bg;
        visuals.widgets.hovered.weak_bg_fill = self.tab_active_bg;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, self.accent);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, self.text);

        visuals.widgets.active.bg_fill = self.accent;
        visuals.widgets.active.weak_bg_fill = self.accent;
        visuals.widgets.active.bg_stroke = Stroke::new(1.0, self.accent);
        visuals.widgets.active.fg_stroke = Stroke::new(1.0, self.text);

        visuals.widgets.open.bg_fill = self.tab_active_bg;
        visuals.widgets.open.weak_bg_fill = self.tab_active_bg;
        visuals.widgets.open.bg_stroke = Stroke::new(1.0, self.accent);
        visuals.widgets.open.fg_stroke = Stroke::new(1.0, self.text);
        visuals
    }
}

/// Встроенные шрифты вместо default-шрифтов egui (Inter, SIL OFL 1.1).
///
/// `Inter-Regular.ttf` и `Inter-Bold.ttf` лежат в `assets/fonts` (лицензия
/// рядом, `LICENSE.txt`); `Hack`/emoji остаются из встроенных default-шрифтов
/// egui как fallback и моноширинное семейство.
const INTER_REGULAR: &[u8] = include_bytes!("../../assets/fonts/Inter-Regular.ttf");
const INTER_BOLD: &[u8] = include_bytes!("../../assets/fonts/Inter-Bold.ttf");

/// Установить шрифты приложения в `egui::Context` (Inter первым в
/// пропорциональном семействе, fallback — default-шрифты egui).
pub fn install_fonts(ctx: &Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts
        .font_data
        .insert("Inter".to_owned(), Arc::new(egui::FontData::from_static(INTER_REGULAR)));
    fonts
        .font_data
        .insert("Inter-Bold".to_owned(), Arc::new(egui::FontData::from_static(INTER_BOLD)));
    fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "Inter".to_owned());
    fonts
        .families
        .entry(egui::FontFamily::Monospace)
        .or_default()
        .insert(0, "Inter-Bold".to_owned());
    ctx.set_fonts(fonts);
}

/// Контрастный текст для фона (светлый на тёмном, тёмный на светлом).
fn contrast_text(background: Color32) -> Color32 {
    let [red, green, blue, _] = background.to_array();
    let luminance = 299_u32 * u32::from(red) + 587_u32 * u32::from(green) + 114 * u32::from(blue);
    if luminance > 140_000 {
        Color32::from_rgb(0x1D, 0x1B, 0x20)
    } else {
        Color32::from_rgb(0xE8, 0xE6, 0xEA)
    }
}

/// Применить тему к контексту `egui` (переключение на лету без перезапуска).
pub fn apply(ctx: &Context, kind: ThemeKind) {
    let palette = kind.palette();
    let theme = if kind.is_dark() { EguiTheme::Dark } else { EguiTheme::Light };
    let preference = match theme {
        EguiTheme::Dark => ThemePreference::Dark,
        EguiTheme::Light => ThemePreference::Light,
    };
    ctx.set_theme(preference);
    ctx.set_visuals_of(theme, palette.visuals());
    ctx.style_mut_of(theme, |style| {
        style.spacing.item_spacing = egui::vec2(6.0, 4.0);
        style.spacing.button_padding = egui::vec2(6.0, 2.0);
    });
}

/// Применить базовую тему каркаса вместе с данными темы Java (`ThemeData`):
/// `Visuals` строятся по [`Palette::with_theme`], типографика — по шрифтам
/// темы (`table/status/location bar`).
pub fn apply_with_theme(ctx: &Context, kind: ThemeKind, data: &ThemeData, system: &SystemColors) {
    let palette = kind.palette().with_theme(data, system);
    let visuals = palette.visuals();
    let theme = if kind.is_dark() { EguiTheme::Dark } else { EguiTheme::Light };
    let preference = match theme {
        EguiTheme::Dark => ThemePreference::Dark,
        EguiTheme::Light => ThemePreference::Light,
    };
    ctx.set_theme(preference);
    ctx.set_visuals_of(theme, visuals);
    let cache = ThemeCache::from_theme(data, system);
    let body = cache.font(data::fonts::FILE_TABLE_FONT).font_id();
    ctx.style_mut_of(theme, |style| {
        style.spacing.item_spacing = egui::vec2(6.0, 4.0);
        style.spacing.button_padding = egui::vec2(6.0, 2.0);
        style.text_styles.insert(egui::TextStyle::Body, body);
    });
}

/// Системные цвета по умолчанию (для светлой темы каркаса).
#[must_use]
pub(crate) fn default_system_colors() -> SystemColors {
    SystemColors::from_palette(&ThemeKind::MaterialLight.palette())
}

/// Тёмное ли оформление приложения по настройке `AppearanceMode` и состоянию
/// ОС (порт `AquaDarkMode.isDark`/`effective_dark` без JVM-свойства).
///
/// Swing/Aqua-обходы оригинала для `egui` не нужны: цвета задаёт палитра
/// `ThemeKind`, а системная тёмная тема macOS уже определяется в
/// `mc-os-macos::appearance`.
#[must_use]
pub const fn appearance_is_dark(mode: mc_prefs::AppearanceMode, system_dark: bool) -> bool {
    matches!(mode, mc_prefs::AppearanceMode::Dark)
        || (matches!(mode, mc_prefs::AppearanceMode::System) && system_dark)
}

/// Базовая тема каркаса по `AppearanceMode` и признаку macOS
/// (`AquaDarkMode`/`MacAppearance`).
#[must_use]
pub const fn theme_for_appearance(
    mode: mc_prefs::AppearanceMode,
    system_dark: bool,
    macos: bool,
) -> ThemeKind {
    let dark = appearance_is_dark(mode, system_dark);
    match (macos, dark) {
        (true, true) => ThemeKind::MacOsDark,
        (true, false) => ThemeKind::MacOsLight,
        (false, true) => ThemeKind::MaterialDark,
        (false, false) => ThemeKind::MaterialLight,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_next__cycles_through_all_variants__back_to_start() {
        let mut kind = ThemeKind::MaterialLight;
        for expected in &ThemeKind::ALL[1..] {
            kind = kind.next();
            assert_eq!(kind, *expected);
        }
        assert_eq!(kind.next(), ThemeKind::ALL[0]);
    }

    #[test]
    fn kind_is_dark__matches_variant() {
        assert!(!ThemeKind::MaterialLight.is_dark());
        assert!(ThemeKind::MaterialDark.is_dark());
        assert!(!ThemeKind::MacOsLight.is_dark());
        assert!(ThemeKind::MacOsDark.is_dark());
    }

    #[test]
    fn kind_label__unique_and_non_empty() {
        let labels: Vec<&str> = ThemeKind::ALL.iter().map(|k| k.label()).collect();
        assert!(labels.iter().all(|l| !l.is_empty()));
        let mut sorted = labels.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), labels.len());
    }

    #[test]
    fn palette__material_light__baseline_colors() {
        let palette = ThemeKind::MaterialLight.palette();
        assert!(!palette.is_dark);
        assert_eq!(palette.accent, Color32::from_rgb(0x67, 0x50, 0xA4));
        assert_eq!(palette.panel_bg, Color32::from_rgb(0xFE, 0xF7, 0xFF));
        assert_eq!(palette.text, Color32::from_rgb(0x1D, 0x1B, 0x20));
    }

    #[test]
    fn palette__material_dark__baseline_colors() {
        let palette = ThemeKind::MaterialDark.palette();
        assert!(palette.is_dark);
        assert_eq!(palette.accent, Color32::from_rgb(0xD0, 0xBC, 0xFF));
        assert_eq!(palette.panel_bg, Color32::from_rgb(0x1F, 0x20, 0x24));
        assert_eq!(palette.text, Color32::from_rgb(0xE8, 0xE6, 0xEA));
        assert_eq!(palette.status_bar_text, palette.text);
    }

    #[test]
    fn palette__macos_light__distinct_from_material_and_light() {
        let palette = ThemeKind::MacOsLight.palette();
        assert!(!palette.is_dark);
        assert_eq!(palette.accent, Color32::from_rgb(0x00, 0x7A, 0xFF));
        assert_ne!(palette, ThemeKind::MaterialLight.palette());
    }

    #[test]
    fn palette__macos_dark__dark_flag_and_accent() {
        let palette = ThemeKind::MacOsDark.palette();
        assert!(palette.is_dark);
        assert_eq!(palette.accent, Color32::from_rgb(0x0A, 0x84, 0xFF));
    }

    #[test]
    fn visuals__dark_palette__sets_dark_mode_and_colors() {
        let palette = ThemeKind::MacOsDark.palette();
        let visuals = palette.visuals();
        assert!(visuals.dark_mode);
        assert_eq!(visuals.panel_fill, palette.panel_bg);
        assert_eq!(visuals.override_text_color, Some(palette.text));
        assert_eq!(visuals.selection.bg_fill, palette.accent);
    }

    #[test]
    fn apply__light_then_dark__switches_context_theme_and_visuals() {
        let ctx = Context::default();
        apply(&ctx, ThemeKind::MaterialLight);
        assert_eq!(ctx.theme(), EguiTheme::Light);
        assert_eq!(
            ctx.style_of(EguiTheme::Light).visuals.panel_fill,
            ThemeKind::MaterialLight.palette().panel_bg
        );

        apply(&ctx, ThemeKind::MaterialDark);
        assert_eq!(ctx.theme(), EguiTheme::Dark);
        assert_eq!(
            ctx.style_of(EguiTheme::Dark).visuals.panel_fill,
            ThemeKind::MaterialDark.palette().panel_bg
        );
        assert_eq!(ctx.style_of(EguiTheme::Dark).spacing.button_padding, egui::vec2(6.0, 2.0));
    }

    #[test]
    fn palette_with_theme__overrides_panel_status_and_text() {
        let base = ThemeKind::MaterialLight.palette();
        let system = SystemColors::from_palette(&base);
        let mut data = ThemeData::new();
        data.set_color(
            data::colors::FILE_TABLE_BACKGROUND_COLOR,
            Some(ThemeColor::rgb(0x10, 0x20, 0x30)),
        );
        data.set_color(
            data::colors::STATUS_BAR_BACKGROUND_COLOR,
            Some(ThemeColor::rgb(0x40, 0x50, 0x60)),
        );
        let palette = base.with_theme(&data, &system);
        assert_eq!(palette.panel_bg, Color32::from_rgb(0x10, 0x20, 0x30));
        assert_eq!(palette.status_bar_bg, Color32::from_rgb(0x40, 0x50, 0x60));
        assert_eq!(palette.status_bar_text, contrast_text(palette.status_bar_bg));
        assert_eq!(contrast_text(Color32::WHITE), Color32::from_rgb(0x1D, 0x1B, 0x20));
        assert_eq!(contrast_text(Color32::BLACK), Color32::from_rgb(0xE8, 0xE6, 0xEA));
        assert_eq!(palette.tab_bar_bg, base.tab_bar_bg);
        assert_eq!(palette.accent, base.accent);
    }

    #[test]
    fn apply_with_theme__sets_visuals_and_body_font() {
        let ctx = Context::default();
        let kind = ThemeKind::MaterialDark;
        let system = SystemColors::from_palette(&kind.palette());
        let mut data = ThemeData::new();
        data.set_font(data::fonts::FILE_TABLE_FONT, Some(ThemeFont::monospace(14)));
        apply_with_theme(&ctx, kind, &data, &system);
        assert_eq!(ctx.theme(), EguiTheme::Dark);
        let style = ctx.style_of(EguiTheme::Dark);
        assert_eq!(style.visuals.panel_fill, kind.palette().panel_bg);
        assert_eq!(
            style.text_styles.get(&egui::TextStyle::Body),
            Some(&egui::FontId::new(14.0, egui::FontFamily::Monospace))
        );
    }

    #[test]
    fn install_fonts__registers_inter_family() {
        let ctx = Context::default();
        install_fonts(&ctx);
        ctx.run_ui(egui::RawInput::default(), |ui| {
            let _ = ui.painter().layout_no_wrap(
                "Hello".to_owned(),
                egui::FontId::proportional(12.0),
                Color32::WHITE,
            );
        })
        .drop_without_applying_deltas();
    }

    #[test]
    fn appearance__modes__map_to_dark_and_theme_kind() {
        use mc_prefs::AppearanceMode;
        assert!(!appearance_is_dark(AppearanceMode::Light, true));
        assert!(appearance_is_dark(AppearanceMode::Dark, false));
        assert!(appearance_is_dark(AppearanceMode::System, true));
        assert!(!appearance_is_dark(AppearanceMode::System, false));
        assert_eq!(
            theme_for_appearance(AppearanceMode::Light, true, false),
            ThemeKind::MaterialLight
        );
        assert_eq!(
            theme_for_appearance(AppearanceMode::Dark, false, false),
            ThemeKind::MaterialDark
        );
        assert_eq!(theme_for_appearance(AppearanceMode::System, true, true), ThemeKind::MacOsDark);
        assert_eq!(
            theme_for_appearance(AppearanceMode::System, false, true),
            ThemeKind::MacOsLight
        );
        assert_eq!(ThemeKind::ALL.len(), 4);
        assert_eq!(
            default_system_colors(),
            SystemColors::from_palette(&ThemeKind::MaterialLight.palette())
        );
    }

    #[test]
    fn apply__macos_light__sets_light_visuals() {
        let ctx = Context::default();
        apply(&ctx, ThemeKind::MacOsLight);
        assert_eq!(ctx.theme(), EguiTheme::Light);
        let visuals = &ctx.style_of(EguiTheme::Light).visuals;
        assert!(!visuals.dark_mode);
        assert_eq!(visuals.panel_fill, ThemeKind::MacOsLight.palette().panel_bg);
        assert_eq!(visuals.widgets.active.bg_fill, ThemeKind::MacOsLight.palette().accent);
    }
}
