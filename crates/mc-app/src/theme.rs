//! Темы оформления каркаса приложения.
//!
//! Решение владельца (этап 11.1): собственная тема без сторонних theme-крейтов.
//! Палитры: Material Design 3 (baseline-схема, светлая/тёмная) и macOS-подобная
//! (светлая/тёмная). Применение — через `egui::Visuals`/`Style`; шрифты не
//! бандлятся (лицензия SF Pro не позволяет; выбор открытого шрифта и полная
//! стилизация виджетов — этап 11.9).

use egui::{Color32, Context, Stroke, Theme, ThemePreference, Visuals};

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
                text: Color32::from_rgb(0x1D, 0x1B, 0x20),
                text_weak: Color32::from_rgb(0x49, 0x45, 0x4F),
                accent: Color32::from_rgb(0x67, 0x50, 0xA4),
                border: Color32::from_rgb(0x79, 0x74, 0x7E),
                splitter: Color32::from_rgb(0xCA, 0xC4, 0xD0),
                splitter_hover: Color32::from_rgb(0x67, 0x50, 0xA4),
            },
            Self::MaterialDark => Palette {
                is_dark: true,
                window_bg: Color32::from_rgb(0x14, 0x12, 0x18),
                panel_bg: Color32::from_rgb(0x14, 0x12, 0x18),
                panel_alt_bg: Color32::from_rgb(0x1D, 0x1B, 0x20),
                tab_bar_bg: Color32::from_rgb(0x21, 0x1F, 0x26),
                tab_active_bg: Color32::from_rgb(0x4A, 0x44, 0x58),
                tab_inactive_bg: Color32::from_rgb(0x21, 0x1F, 0x26),
                status_bar_bg: Color32::from_rgb(0x21, 0x1F, 0x26),
                text: Color32::from_rgb(0xE6, 0xE0, 0xE9),
                text_weak: Color32::from_rgb(0xCA, 0xC4, 0xD0),
                accent: Color32::from_rgb(0xD0, 0xBC, 0xFF),
                border: Color32::from_rgb(0x93, 0x8F, 0x99),
                splitter: Color32::from_rgb(0x49, 0x45, 0x4F),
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

/// Применить тему к контексту `egui` (переключение на лету без перезапуска).
pub fn apply(ctx: &Context, kind: ThemeKind) {
    let palette = kind.palette();
    let theme = if kind.is_dark() { Theme::Dark } else { Theme::Light };
    let preference = match theme {
        Theme::Dark => ThemePreference::Dark,
        Theme::Light => ThemePreference::Light,
    };
    ctx.set_theme(preference);
    ctx.set_visuals_of(theme, palette.visuals());
    ctx.style_mut_of(theme, |style| {
        style.spacing.item_spacing = egui::vec2(6.0, 4.0);
        style.spacing.button_padding = egui::vec2(6.0, 2.0);
    });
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
        assert_eq!(palette.panel_bg, Color32::from_rgb(0x14, 0x12, 0x18));
        assert_eq!(palette.text, Color32::from_rgb(0xE6, 0xE0, 0xE9));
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
        assert_eq!(ctx.theme(), Theme::Light);
        assert_eq!(
            ctx.style_of(Theme::Light).visuals.panel_fill,
            ThemeKind::MaterialLight.palette().panel_bg
        );

        apply(&ctx, ThemeKind::MaterialDark);
        assert_eq!(ctx.theme(), Theme::Dark);
        assert_eq!(
            ctx.style_of(Theme::Dark).visuals.panel_fill,
            ThemeKind::MaterialDark.palette().panel_bg
        );
        assert_eq!(ctx.style_of(Theme::Dark).spacing.button_padding, egui::vec2(6.0, 2.0));
    }

    #[test]
    fn apply__macos_light__sets_light_visuals() {
        let ctx = Context::default();
        apply(&ctx, ThemeKind::MacOsLight);
        assert_eq!(ctx.theme(), Theme::Light);
        let visuals = &ctx.style_of(Theme::Light).visuals;
        assert!(!visuals.dark_mode);
        assert_eq!(visuals.panel_fill, ThemeKind::MacOsLight.palette().panel_bg);
        assert_eq!(visuals.widgets.active.bg_fill, ThemeKind::MacOsLight.palette().accent);
    }
}
