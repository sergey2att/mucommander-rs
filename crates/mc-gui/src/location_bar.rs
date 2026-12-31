//! Адресная строка панели, кнопки навигации и «хлебные крошки».
//!
//! Порт `ui/main/LocationBar.java`, `LocationTextField.java` и
//! `BreadcrumbBar.java` (Java-оригинал, коммит `cb3d4df`):
//!
//! - поле адреса показывает локальный путь без `file://localhost` и полный URL
//!   для остальных схем (`LocationTextField.locationChanging`);
//! - Enter разбирает введённый путь (включая `$ИМЯ` переменной окружения),
//!   Esc возвращает текущую локацию;
//! - при удержании Ctrl/⌘ дольше 250 мс вместо поля показываются «хлебные
//!   крошки» — кликабельные сегменты пути до корня (`BreadcrumbBar`);
//! - кнопки «назад»/«вперёд»/«вверх» активны, если есть куда перейти и
//!   вкладка не заблокирована (`GoBackAction`/`GoForwardAction`/
//!   `GoToParentAction`).
//!
//! - автодополнение пути (`ui/autocomplete/*`) — всплывающий список подсказок
//!   с задержками показа и навигацией клавишами; закладки и выбор тома —
//!   11.17/11.19.

use std::time::{Duration, Instant};

use egui::{
    Align2, Area, Color32, FontId, Frame, Id, Key, Order, Pos2, Rect, ScrollArea, Sense, Stroke,
    StrokeKind, TextEdit, Ui, vec2,
};

use mc_vfs::FileUrl;

use crate::autocomplete::{Autocomplete, Completer, VISIBLE_ROW_COUNT};
use crate::theme::Palette;
use crate::vfs::{self, Vfs};

/// Высота строки адресной строки.
pub const LOCATION_BAR_HEIGHT: f32 = 24.0;
/// Ширина кнопки навигации (назад/вперёд/вверх).
pub const NAV_BUTTON_WIDTH: f32 = 22.0;
/// Задержка показа «хлебных крошек» при удержании Ctrl/⌘
/// (`LocationBar.BREADCRUMB_SHOW_DELAY_MS`).
pub const BREADCRUMB_SHOW_DELAY: Duration = Duration::from_millis(250);
/// Высота строки всплывающего списка подсказок.
pub const AUTOCOMPLETE_ROW_HEIGHT: f32 = 18.0;

/// Действие навигации, выбранное в адресной строке за кадр.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocationAction {
    /// Перейти к разобранной локации.
    Navigate(Box<FileUrl>),
    /// Назад по истории вкладки.
    Back,
    /// Вперёд по истории вкладки.
    Forward,
    /// В родительский каталог.
    Parent,
}

/// Кнопки навигации и поле адреса одной панели.
pub struct LocationBar {
    text: String,
    last_displayed: Option<String>,
    hold_started: Option<Instant>,
    breadcrumb_visible: bool,
    autocomplete: Autocomplete,
    font: FontId,
    focus_requested: bool,
}

impl LocationBar {
    /// Создать строку с текстом текущей локации.
    #[must_use]
    pub fn new(location: &FileUrl) -> Self {
        Self {
            text: vfs::display_location(location),
            last_displayed: Some(vfs::display_location(location)),
            hold_started: None,
            breadcrumb_visible: false,
            autocomplete: Autocomplete::new(Completer::location()),
            font: FontId::proportional(12.0),
            focus_requested: false,
        }
    }

    /// Задать шрифт адресной строки из темы (`ThemeData` `LOCATION_BAR_FONT`).
    pub fn set_font(&mut self, font: FontId) {
        self.font = font;
    }

    /// Текущий шрифт адресной строки.
    #[must_use]
    pub const fn font(&self) -> &FontId {
        &self.font
    }

    /// Запросить фокус на поле адреса с выделением всего пути
    /// (`ChangeLocationAction`): применяется на следующем кадре `show`.
    pub const fn request_focus(&mut self) {
        self.focus_requested = true;
    }

    /// Текущее содержимое поля адреса (для тестов и отладки).
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Показаны ли сейчас «хлебные крошки».
    #[must_use]
    pub const fn breadcrumb_visible(&self) -> bool {
        self.breadcrumb_visible
    }

    /// Отрисовать строку в прямоугольнике `rect` и вернуть выбранное действие.
    ///
    /// `now` передаётся явно, чтобы задержку «хлебных крошек» можно было
    /// проверить без ожидания. `has_back`/`has_forward`/`has_parent` и
    /// `locked` определяют доступность кнопок навигации; `active_panel` —
    /// подсветку активной панели.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        location: &FileUrl,
        vfs: &Vfs,
        palette: Palette,
        salt: usize,
        has_back: bool,
        has_forward: bool,
        locked: bool,
        now: Instant,
    ) -> Option<LocationAction> {
        if rect.width() <= 0.0 || rect.height() <= 0.0 {
            return None;
        }
        ui.painter().rect_filled(rect, 0.0, palette.panel_bg);
        ui.painter().line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            Stroke::new(1.0, palette.border),
        );

        let layout = BarLayout::new(rect);
        let mut action = None;

        let has_parent = !locked && location.parent().is_some();
        if nav_button(
            ui,
            layout.back,
            palette,
            Id::unique(("mc-nav-back", salt)),
            has_back && !locked,
            NavGlyph::Back,
        ) {
            action = Some(LocationAction::Back);
        }
        if nav_button(
            ui,
            layout.forward,
            palette,
            Id::unique(("mc-nav-forward", salt)),
            has_forward && !locked,
            NavGlyph::Forward,
        ) {
            action = Some(LocationAction::Forward);
        }
        if nav_button(
            ui,
            layout.up,
            palette,
            Id::unique(("mc-nav-up", salt)),
            has_parent,
            NavGlyph::Up,
        ) {
            action = Some(LocationAction::Parent);
        }

        let field_id = Id::unique(("mc-location-field", salt));
        if self.focus_requested {
            self.focus_requested = false;
            let end = self.text.chars().count();
            let mut state = TextEdit::load_state(ui.ctx(), field_id).unwrap_or_default();
            state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(end),
            )));
            TextEdit::store_state(ui.ctx(), field_id, state);
            ui.ctx().memory_mut(|memory| memory.request_focus(field_id));
        }
        let focused = ui.memory(|memory| memory.has_focus(field_id));
        self.update_breadcrumb(ui, focused, now);
        if self.breadcrumb_visible {
            self.autocomplete.hide();
            if let Some(target) =
                Self::show_breadcrumb(ui, layout.field, location, palette, salt, &self.font)
            {
                action = Some(LocationAction::Navigate(Box::new(target)));
            }
            return action;
        }

        let display = vfs::display_location(location);
        if !focused && self.last_displayed.as_deref() != Some(display.as_str()) {
            self.text = display.clone();
            self.last_displayed = Some(display.clone());
        }
        let field_rect = layout.field;
        ui.painter().rect_filled(field_rect, 3.0, palette.panel_alt_bg);
        ui.painter().rect_stroke(
            field_rect,
            3.0,
            Stroke::new(1.0, if focused { palette.accent } else { palette.border }),
            StrokeKind::Inside,
        );
        // Ctrl+Space открывает список подсказок без задержки и не должен
        // вставить пробел в поле (событие потребляется до TextEdit).
        if focused {
            let modifiers = ui.input(|input| input.modifiers);
            if modifiers.ctrl && ui.input(|input| input.key_pressed(Key::Space)) {
                ui.input_mut(|input| {
                    input.consume_key(modifiers, Key::Space);
                });
                self.autocomplete.open_now(now);
                self.autocomplete.tick(&self.text, vfs, now);
            }
        }
        let edit_rect = field_rect.shrink2(vec2(4.0, 1.0));
        let text_before = self.text.clone();
        let response = ui.put(
            edit_rect,
            TextEdit::singleline(&mut self.text)
                .id(field_id)
                .interactive(!locked)
                .frame(Frame::NONE)
                .font(self.font.clone())
                .text_color(palette.text)
                .desired_width(edit_rect.width()),
        );
        let field_focused = !locked && (focused || response.has_focus());
        if field_focused {
            if response.changed() {
                let deletion = self.text.chars().count() < text_before.chars().count();
                // Автодополнение запускается только при каретке в конце строки
                // (`Completer`: проверка позиции каретки в Java).
                let at_end = egui::text_edit::TextEditState::load(ui.ctx(), field_id)
                    .and_then(|state| state.cursor.char_range())
                    .is_none_or(|range| {
                        range.as_sorted_char_range().end.0 == self.text.chars().count()
                    });
                if at_end {
                    self.autocomplete.on_text_edited(deletion, now);
                } else {
                    self.autocomplete.hide();
                }
            }
            self.autocomplete.tick(&self.text, vfs, now);
            let keys = ui.input(|input| Keys {
                enter: input.key_pressed(Key::Enter),
                escape: input.key_pressed(Key::Escape),
                down: input.key_pressed(Key::ArrowDown),
                up: input.key_pressed(Key::ArrowUp),
                page_down: input.key_pressed(Key::PageDown),
                page_up: input.key_pressed(Key::PageUp),
                home: input.key_pressed(Key::Home),
                end: input.key_pressed(Key::End),
                left: input.key_pressed(Key::ArrowLeft),
            });
            // Событие Enter/Escape не должно доходить до таблицы: после
            // `surrender_focus` в том же кадре `egui_wants_keyboard_input()`
            // уже false, и Enter повторно открыл бы строку `..` новой папки.
            if keys.escape {
                ui.input_mut(|input| {
                    input.consume_key(egui::Modifiers::NONE, Key::Escape);
                });
                if self.autocomplete.visible() {
                    self.autocomplete.hide();
                } else {
                    self.text = display;
                    self.last_displayed = Some(vfs::display_location(location));
                    response.surrender_focus();
                }
            } else if keys.enter {
                ui.input_mut(|input| {
                    input.consume_key(egui::Modifiers::NONE, Key::Enter);
                });
                if self.autocomplete.visible()
                    && let Some(index) = self.autocomplete.selected()
                {
                    if let Some(new_text) = self.autocomplete.accept(index, now) {
                        self.text = new_text;
                    }
                    // TextEdit снимает фокус на Enter; после принятия пункта
                    // оставляем поле активным (как в Java) — иначе следующий
                    // Enter уйдёт в таблицу.
                    ui.ctx().memory_mut(|memory| memory.request_focus(field_id));
                } else {
                    let input = self.text.clone();
                    if let Ok(url) = parse_location(&input, vfs) {
                        self.autocomplete.hide();
                        self.text = vfs::display_location(&url);
                        self.last_displayed = Some(self.text.clone());
                        action = Some(LocationAction::Navigate(Box::new(url)));
                    }
                    response.surrender_focus();
                }
            } else if keys.down {
                if self.autocomplete.visible() {
                    self.autocomplete.select_next();
                } else {
                    self.autocomplete.open_now(now);
                    self.autocomplete.tick(&self.text, vfs, now);
                }
            } else if keys.up {
                self.autocomplete.select_previous();
            } else if keys.page_down {
                self.autocomplete.select_next_page();
            } else if keys.page_up {
                self.autocomplete.select_previous_page();
            } else if keys.home {
                self.autocomplete.select_first();
            } else if keys.end {
                self.autocomplete.select_last();
            } else if keys.left {
                self.autocomplete.hide();
            }
        } else {
            self.autocomplete.hide();
        }
        if self.autocomplete.visible()
            && let Some(index) =
                show_completion_popup(ui, field_rect, palette, salt, &self.autocomplete, &self.font)
            && let Some(new_text) = self.autocomplete.accept(index, now)
        {
            self.text = new_text;
            ui.ctx().memory_mut(|memory| memory.request_focus(field_id));
        }
        action
    }

    /// Обновить состояние показа «хлебных крошек» по удержанию Ctrl/⌘.
    fn update_breadcrumb(&mut self, ui: &Ui, field_focused: bool, now: Instant) {
        let held = ui.input(|input| input.modifiers.ctrl || input.modifiers.mac_cmd);
        if held && !field_focused {
            let started = *self.hold_started.get_or_insert(now);
            self.breadcrumb_visible =
                now.saturating_duration_since(started) >= BREADCRUMB_SHOW_DELAY;
        } else {
            self.hold_started = None;
            self.breadcrumb_visible = false;
        }
    }

    /// Нарисовать «хлебные крошки» и вернуть URL кликнутого сегмента.
    fn show_breadcrumb(
        ui: &Ui,
        rect: Rect,
        location: &FileUrl,
        palette: Palette,
        salt: usize,
        font: &FontId,
    ) -> Option<FileUrl> {
        let segments = breadcrumb_segments(location);
        let font = font.clone();
        let mut x = rect.min.x + 4.0;
        let max_x = rect.max.x - 4.0;
        let mut target = None;
        let last_index = segments.len().saturating_sub(1);
        for (index, (label, url)) in segments.iter().enumerate() {
            if index > 0 {
                let sep = "›";
                let sep_width = ui
                    .painter()
                    .layout_no_wrap(sep.to_owned(), font.clone(), Color32::WHITE)
                    .size()
                    .x;
                if x + sep_width > max_x {
                    break;
                }
                ui.painter().text(
                    Pos2::new(x, rect.center().y),
                    Align2::LEFT_CENTER,
                    sep,
                    font.clone(),
                    palette.text_weak,
                );
                x += sep_width + 6.0;
            }
            let width =
                ui.painter().layout_no_wrap(label.clone(), font.clone(), Color32::WHITE).size().x;
            if x + width > max_x {
                break;
            }
            let is_last = index == last_index;
            let seg_rect = Rect::from_min_size(
                Pos2::new(x, rect.min.y + 2.0),
                vec2(width, rect.height() - 4.0),
            );
            let response = ui.interact(
                seg_rect,
                Id::unique(("mc-breadcrumb", salt, index)),
                if is_last { Sense::hover() } else { Sense::click() },
            );
            let color = if is_last {
                palette.text
            } else if response.hovered() {
                palette.accent
            } else {
                palette.text_weak
            };
            ui.painter().text(
                Pos2::new(x, rect.center().y),
                Align2::LEFT_CENTER,
                label,
                font.clone(),
                color,
            );
            if !is_last && response.hovered() {
                ui.painter().line_segment(
                    [
                        Pos2::new(x, rect.center().y + 7.0),
                        Pos2::new(x + width, rect.center().y + 7.0),
                    ],
                    Stroke::new(1.0, palette.accent),
                );
            }

            if !is_last && response.clicked() {
                target = Some(url.clone());
            }
            x += width + 6.0;
        }
        target
    }
}

/// Нажатия клавиш, обрабатываемые адресной строкой за кадр.
#[allow(clippy::struct_excessive_bools)]
struct Keys {
    enter: bool,
    escape: bool,
    down: bool,
    up: bool,
    page_down: bool,
    page_up: bool,
    home: bool,
    end: bool,
    left: bool,
}

/// Нарисовать всплывающий список подсказок под полем и вернуть индекс
/// пункта, по которому сделан двойной клик (`acceptListItem`).
#[allow(clippy::cast_precision_loss)]
fn show_completion_popup(
    ui: &Ui,
    field_rect: Rect,
    palette: Palette,
    salt: usize,
    autocomplete: &Autocomplete,
    font: &FontId,
) -> Option<usize> {
    let width = field_rect.width().max(160.0);
    let max_height = AUTOCOMPLETE_ROW_HEIGHT * VISIBLE_ROW_COUNT as f32;
    let mut clicked = None;
    Area::new(Id::unique(("mc-completion-popup", salt)))
        .order(Order::Foreground)
        .fixed_pos(Pos2::new(field_rect.min.x, field_rect.max.y + 1.0))
        .show(ui.ctx(), |ui| {
            Frame::NONE
                .fill(palette.panel_bg)
                .stroke(Stroke::new(1.0, palette.border))
                .inner_margin(2.0)
                .show(ui, |ui| {
                    ScrollArea::vertical()
                        .id_salt(("mc-completion-scroll", salt))
                        .max_height(max_height)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.set_width(width);
                            for (index, suggestion) in autocomplete.suggestions().iter().enumerate()
                            {
                                let selected = autocomplete.selected() == Some(index);
                                let (rect, response) = ui.allocate_exact_size(
                                    vec2(width, AUTOCOMPLETE_ROW_HEIGHT),
                                    Sense::click(),
                                );
                                if selected {
                                    ui.painter().rect_filled(rect, 2.0, palette.tab_active_bg);
                                } else if response.hovered() {
                                    ui.painter().rect_filled(rect, 2.0, palette.panel_alt_bg);
                                }
                                ui.painter().text(
                                    Pos2::new(rect.min.x + 4.0, rect.center().y),
                                    Align2::LEFT_CENTER,
                                    suggestion,
                                    font.clone(),
                                    if selected { palette.accent } else { palette.text },
                                );
                                if selected {
                                    ui.scroll_to_rect(rect, None);
                                }
                                if response.double_clicked() {
                                    clicked = Some(index);
                                }
                            }
                        });
                });
        });
    clicked
}

/// Прямоугольники элементов строки.
struct BarLayout {
    back: Rect,
    forward: Rect,
    up: Rect,
    field: Rect,
}

impl BarLayout {
    fn new(rect: Rect) -> Self {
        let padding = 4.0;
        let button = NAV_BUTTON_WIDTH.min(rect.width() / 4.0);
        let y = rect.min.y + 2.0;
        let height = (rect.height() - 4.0).max(0.0);
        let back = Rect::from_min_size(Pos2::new(rect.min.x + padding, y), vec2(button, height));
        let forward = Rect::from_min_size(Pos2::new(back.max.x + 2.0, y), vec2(button, height));
        let up = Rect::from_min_size(Pos2::new(forward.max.x + 2.0, y), vec2(button, height));
        let field_x = up.max.x + 4.0;
        let field = Rect::from_min_max(
            Pos2::new(field_x, y),
            Pos2::new((rect.max.x - padding).max(field_x), y + height),
        );
        Self { back, forward, up, field }
    }
}

/// Направление стрелки кнопки навигации.
#[derive(Debug, Clone, Copy)]
enum NavGlyph {
    Back,
    Forward,
    Up,
}

/// Нарисовать кнопку навигации; вернуть `true` при клике (если активна).
fn nav_button(
    ui: &Ui,
    rect: Rect,
    palette: Palette,
    id: Id,
    enabled: bool,
    glyph: NavGlyph,
) -> bool {
    if rect.width() <= 0.0 {
        return false;
    }
    let response = ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
    if enabled && response.hovered() {
        ui.painter().rect_filled(rect, 3.0, palette.tab_active_bg);
    }
    let color = if enabled {
        if response.hovered() { palette.accent } else { palette.text }
    } else {
        palette.border
    };
    let center = rect.center();
    let size = 4.0;
    let half = size * 0.5;
    let points = match glyph {
        NavGlyph::Back => vec![
            Pos2::new(center.x + half, center.y - size),
            Pos2::new(center.x - half, center.y),
            Pos2::new(center.x + half, center.y + size),
        ],
        NavGlyph::Forward => vec![
            Pos2::new(center.x - half, center.y - size),
            Pos2::new(center.x + half, center.y),
            Pos2::new(center.x - half, center.y + size),
        ],
        NavGlyph::Up => vec![
            Pos2::new(center.x - size, center.y + half),
            Pos2::new(center.x, center.y - half),
            Pos2::new(center.x + size, center.y + half),
        ],
    };
    ui.painter().add(egui::Shape::convex_polygon(points, color, Stroke::new(1.0, color)));
    enabled && response.clicked()
}

/// Разобрать введённую строку: подстановка `$ПЕРЕМЕННОЙ` (`LocationTextField.
/// textFieldValidated`) и разбор локации через VFS.
pub fn parse_location(input: &str, vfs: &Vfs) -> Result<FileUrl, mc_vfs::UrlError> {
    let expanded = expand_variable(input, |name| std::env::var(name).ok());
    vfs.parse(&expanded)
}

/// Подставить значение переменной окружения, если строка начинается с `$`
/// (как в `LocationTextField`: несуществующая переменная оставляет строку).
fn expand_variable(input: &str, lookup: impl Fn(&str) -> Option<String>) -> String {
    if let Some(name) = input.strip_prefix('$')
        && let Some(value) = lookup(name)
    {
        return value;
    }
    input.to_owned()
}

/// Сегменты пути от корня к текущей локации (`BreadcrumbBar.setFile`): имя
/// сегмента и URL этого каталога.
#[must_use]
pub fn breadcrumb_segments(location: &FileUrl) -> Vec<(String, FileUrl)> {
    let mut stack = Vec::new();
    let mut current = Some(location.clone());
    while let Some(url) = current {
        let label = segment_label(&url);
        current = url.parent();
        stack.push((label, url));
    }
    stack.reverse();
    stack
}

fn segment_label(url: &FileUrl) -> String {
    if let Some(name) = url.filename() {
        return name.to_owned();
    }
    if url.path() == "/" || url.path().is_empty() {
        if vfs::is_local(url) || url.host().is_none() {
            "/".to_owned()
        } else {
            url.host().unwrap_or("/").to_owned()
        }
    } else {
        url.path().to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemeKind;
    use egui::{Context, Event, Modifiers, PointerButton, RawInput};

    fn url(location: &str) -> FileUrl {
        Vfs::new().parse(location).expect("url")
    }

    fn palette() -> Palette {
        ThemeKind::MaterialLight.palette()
    }

    fn rect() -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(400.0, LOCATION_BAR_HEIGHT))
    }

    #[allow(clippy::too_many_arguments)]
    fn run(
        ctx: &Context,
        events: Vec<Event>,
        bar: &mut LocationBar,
        location: &FileUrl,
        vfs: &Vfs,
        has_back: bool,
        has_forward: bool,
        locked: bool,
        now: Instant,
    ) -> Option<LocationAction> {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 30.0))),
            events,
            ..Default::default()
        };
        let mut action = None;
        ctx.run_ui(input, |ui| {
            action = bar.show(
                ui,
                rect(),
                location,
                vfs,
                palette(),
                0,
                has_back,
                has_forward,
                locked,
                now,
            );
        })
        .drop_without_applying_deltas();
        action
    }

    fn click_at(
        ctx: &Context,
        pos: Pos2,
        bar: &mut LocationBar,
        location: &FileUrl,
        vfs: &Vfs,
        has_back: bool,
        has_forward: bool,
    ) -> Option<LocationAction> {
        let now = Instant::now();
        run(
            ctx,
            vec![Event::PointerMoved(pos)],
            bar,
            location,
            vfs,
            has_back,
            has_forward,
            false,
            now,
        );
        run(
            ctx,
            vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
            bar,
            location,
            vfs,
            has_back,
            has_forward,
            false,
            now,
        );
        run(
            ctx,
            vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
            bar,
            location,
            vfs,
            has_back,
            has_forward,
            false,
            now,
        )
    }

    #[test]
    fn new__location__shows_display_location() {
        let local = url("/tmp/work");
        let bar = LocationBar::new(&local);
        assert_eq!(bar.text(), "/tmp/work");
        assert!(!bar.breadcrumb_visible());
        let remote = url("ftp://host/dir");
        assert_eq!(LocationBar::new(&remote).text(), "ftp://host/dir");
    }

    #[test]
    fn expand_variable__named_variable__substituted() {
        let lookup = |name: &str| (name == "HOME").then(|| "/home/u".to_owned());
        assert_eq!(expand_variable("$HOME", lookup), "/home/u");
        assert_eq!(expand_variable("$NOPE", lookup), "$NOPE");
        assert_eq!(expand_variable("/tmp", lookup), "/tmp");
    }

    #[test]
    fn parse_location__absolute_and_url__resolved() {
        let vfs = Vfs::new();
        assert_eq!(parse_location("/tmp", &vfs).expect("local").path(), "/tmp");
        assert_eq!(parse_location("ftp://host/dir", &vfs).expect("remote").scheme(), "ftp");
        assert!(parse_location("relative/path", &vfs).is_err());
        // Строка с `$` задействует подстановку переменной окружения.
        let expanded = parse_location("$HOME", &vfs);
        if let Ok(home) = std::env::var("HOME") {
            assert_eq!(expanded.expect("home path").path(), home);
        }
    }

    #[test]
    fn breadcrumb_segments__nested_path__root_first_with_urls() {
        let segments = breadcrumb_segments(&url("/a/b/c"));
        let labels: Vec<&str> = segments.iter().map(|(label, _)| label.as_str()).collect();
        assert_eq!(labels, vec!["/", "a", "b", "c"]);
        assert_eq!(segments[1].1.path(), "/a/");
        assert_eq!(segments[3].1.path(), "/a/b/c");
    }

    #[test]
    fn breadcrumb_segments__root__single_segment() {
        let segments = breadcrumb_segments(&url("/"));
        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0].0, "/");
    }

    #[test]
    fn breadcrumb_segments__remote_root__host_label() {
        let segments = breadcrumb_segments(&url("ftp://host/"));
        assert_eq!(segments[0].0, "host");
    }

    #[test]
    fn request_focus__selects_whole_path_and_focuses_field() {
        let ctx = Context::default();
        let vfs = Vfs::new();
        let location = url("/a/b");
        let mut bar = LocationBar::new(&location);
        bar.request_focus();
        let now = Instant::now();
        let field_id = Id::unique(("mc-location-field", 0));
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 30.0))),
            ..Default::default()
        };
        ctx.run_ui(input, |ui| {
            bar.show(ui, rect(), &location, &vfs, palette(), 0, false, false, false, now);
        })
        .drop_without_applying_deltas();
        assert!(ctx.memory(|memory| memory.has_focus(field_id)));
        let state = TextEdit::load_state(&ctx, field_id).expect("state");
        let range = state.cursor.char_range().expect("selection");
        let start = range.primary.index.0.min(range.secondary.index.0);
        let end = range.primary.index.0.max(range.secondary.index.0);
        assert_eq!((start, end), (0, bar.text().chars().count()));
    }

    #[test]
    fn show__escape_restores_current_location() {
        let ctx = Context::default();
        let vfs = Vfs::new();
        let location = url("/a/b");
        let mut bar = LocationBar::new(&location);
        let now = Instant::now();
        let field_id = Id::unique(("mc-location-field", 0));
        bar.text = "/changed".to_owned();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 30.0))),
            events: vec![Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        ctx.run_ui(input, |ui| {
            ui.ctx().memory_mut(|memory| memory.request_focus(field_id));
            bar.show(ui, rect(), &location, &vfs, palette(), 0, false, false, false, now);
        })
        .drop_without_applying_deltas();
        assert_eq!(bar.text(), "/a/b");
    }

    #[test]
    fn show__enter_on_focused_field__parses_location() {
        let ctx = Context::default();
        let vfs = Vfs::new();
        let location = url("/a/b");
        let mut bar = LocationBar::new(&location);
        let now = Instant::now();
        bar.text = "/tmp".to_owned();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 30.0))),
            events: vec![Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        let mut action = None;
        let mut enter_remaining = true;
        let field_id = Id::unique(("mc-location-field", 0));
        ctx.run_ui(input, |ui| {
            ui.ctx().memory_mut(|memory| memory.request_focus(field_id));
            action = bar.show(ui, rect(), &location, &vfs, palette(), 0, false, false, false, now);
            enter_remaining = ui.input(|input| input.key_pressed(Key::Enter));
        })
        .drop_without_applying_deltas();
        assert_eq!(action, Some(LocationAction::Navigate(Box::new(url("/tmp")))));
        assert_eq!(bar.text(), "/tmp");
        assert!(!enter_remaining, "Enter не должен доходить до таблицы");
    }

    #[test]
    fn show__invalid_enter__keeps_text_without_action() {
        let ctx = Context::default();
        let vfs = Vfs::new();
        let location = url("/a/b");
        let mut bar = LocationBar::new(&location);
        let now = Instant::now();
        bar.text = "relative/path".to_owned();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 30.0))),
            events: vec![Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        let mut action = None;
        let field_id = Id::unique(("mc-location-field", 0));
        ctx.run_ui(input, |ui| {
            ui.ctx().memory_mut(|memory| memory.request_focus(field_id));
            action = bar.show(ui, rect(), &location, &vfs, palette(), 0, false, false, false, now);
        })
        .drop_without_applying_deltas();
        assert!(action.is_none());
        assert_eq!(bar.text(), "relative/path");
    }

    #[test]
    fn show__nav_buttons__disabled_without_history_or_locked() {
        let ctx = Context::default();
        let vfs = Vfs::new();
        let location = url("/a/b");
        let mut bar = LocationBar::new(&location);
        let layout = BarLayout::new(rect());
        let now = Instant::now();
        assert!(run(&ctx, vec![], &mut bar, &location, &vfs, false, true, false, now).is_none());
        let action = click_at(&ctx, layout.back.center(), &mut bar, &location, &vfs, true, false);
        assert_eq!(action, Some(LocationAction::Back));
        // Кнопка вперёд при has_forward = true.
        let action =
            click_at(&ctx, layout.forward.center(), &mut bar, &location, &vfs, false, true);
        assert_eq!(action, Some(LocationAction::Forward));
        // Кнопка вверх.
        let action = click_at(&ctx, layout.up.center(), &mut bar, &location, &vfs, false, false);
        assert_eq!(action, Some(LocationAction::Parent));
        // Заблокированная вкладка — кнопки неактивны.
        let action = run(
            &ctx,
            vec![Event::PointerMoved(layout.back.center())],
            &mut bar,
            &location,
            &vfs,
            true,
            true,
            true,
            now,
        );
        assert!(action.is_none());
    }

    #[test]
    fn show__breadcrumb_after_delay__visible_and_click_navigates() {
        let ctx = Context::default();
        let vfs = Vfs::new();
        let location = url("/a/b");
        let mut bar = LocationBar::new(&location);
        let t0 = Instant::now();
        let ctrl = Modifiers { ctrl: true, ..Modifiers::NONE };
        run(
            &ctx,
            vec![Event::ModifiersChanged(ctrl)],
            &mut bar,
            &location,
            &vfs,
            false,
            false,
            false,
            t0,
        );
        assert!(!bar.breadcrumb_visible());
        let t1 = t0 + BREADCRUMB_SHOW_DELAY + Duration::from_millis(1);
        run(
            &ctx,
            vec![Event::ModifiersChanged(ctrl)],
            &mut bar,
            &location,
            &vfs,
            false,
            false,
            false,
            t1,
        );
        assert!(bar.breadcrumb_visible());
        // Клик по сегменту "/a" (первый кликабельный после "/").
        let segments = breadcrumb_segments(&location);
        assert_eq!(segments.len(), 3);
        let font = FontId::proportional(12.0);
        let (mut x, mut width1) = (BarLayout::new(rect()).field.min.x + 4.0, 0.0);
        let measure_input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 30.0))),
            ..Default::default()
        };
        ctx.run_ui(measure_input, |ui| {
            let measure = |text: &str| {
                ui.painter().layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE).size().x
            };
            x += measure(&segments[0].0) + 6.0 + measure("›") + 6.0;
            width1 = measure(&segments[1].0);
        })
        .drop_without_applying_deltas();
        let pos = Pos2::new(x + width1 / 2.0, rect().center().y);
        let mut action = None;
        for events in [
            vec![Event::ModifiersChanged(ctrl), Event::PointerMoved(pos)],
            vec![
                Event::ModifiersChanged(ctrl),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: ctrl,
                },
            ],
            vec![
                Event::ModifiersChanged(ctrl),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: ctrl,
                },
            ],
        ] {
            action = run(&ctx, events, &mut bar, &location, &vfs, false, false, false, t1);
        }
        assert_eq!(action, Some(LocationAction::Navigate(Box::new(url("/a")))));
        // Отпускание Ctrl скрывает крошки.
        run(
            &ctx,
            vec![Event::ModifiersChanged(Modifiers::NONE)],
            &mut bar,
            &location,
            &vfs,
            false,
            false,
            false,
            t1,
        );
        assert!(!bar.breadcrumb_visible());
    }

    #[test]
    fn bar_layout__normal_and_narrow__inside_rect() {
        let layout = BarLayout::new(rect());
        assert!(rect().contains_rect(layout.back));
        assert!(rect().contains_rect(layout.forward));
        assert!(rect().contains_rect(layout.up));
        assert!(rect().contains_rect(layout.field));
        assert!(layout.field.width() > 0.0);
        let narrow = Rect::from_min_size(Pos2::ZERO, vec2(20.0, LOCATION_BAR_HEIGHT));
        let layout = BarLayout::new(narrow);
        assert!(layout.field.width() >= 0.0);
    }

    #[allow(clippy::too_many_arguments)]
    fn autocomplete_frame(
        ctx: &Context,
        bar: &mut LocationBar,
        location: &FileUrl,
        vfs: &Vfs,
        events: Vec<Event>,
        now: Instant,
    ) -> Option<LocationAction> {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 30.0))),
            events,
            ..Default::default()
        };
        let mut action = None;
        let field_id = Id::unique(("mc-location-field", 0));
        ctx.run_ui(input, |ui| {
            ui.ctx().memory_mut(|memory| memory.request_focus(field_id));
            action = bar.show(ui, rect(), location, vfs, palette(), 0, false, false, false, now);
        })
        .drop_without_applying_deltas();
        action
    }

    #[test]
    fn show__autocomplete_typing_delay_down_enter__shows_and_accepts() {
        use mc_testkit::TempDir;

        let dir = TempDir::new("gui-location-autocomplete").expect("temp dir");
        std::fs::create_dir(dir.path().join("alpha")).expect("mkdir");
        let vfs = Vfs::new();
        let location = url(dir.path().to_str().expect("utf8"));
        let mut bar = LocationBar::new(&location);
        let ctx = Context::default();
        let t0 = Instant::now();
        // Ввод "/a" в конец пути планирует показ списка через 1500 мс.
        assert!(
            autocomplete_frame(
                &ctx,
                &mut bar,
                &location,
                &vfs,
                vec![Event::Text("/a".to_owned())],
                t0
            )
            .is_none()
        );
        assert_eq!(
            bar.autocomplete.pending_at(),
            Some(t0 + crate::autocomplete::POPUP_DELAY_AT_TEXT_INSERTION)
        );
        assert!(!bar.autocomplete.visible());
        let t1 = t0 + crate::autocomplete::POPUP_DELAY_AT_TEXT_INSERTION;
        assert!(autocomplete_frame(&ctx, &mut bar, &location, &vfs, vec![], t1).is_none());
        assert!(bar.autocomplete.visible());
        assert_eq!(bar.autocomplete.suggestions(), &["alpha/".to_owned()]);
        // Стрелка вниз выбирает первую подсказку, Enter принимает её.
        assert!(
            autocomplete_frame(
                &ctx,
                &mut bar,
                &location,
                &vfs,
                vec![Event::Key {
                    key: Key::ArrowDown,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                t1
            )
            .is_none()
        );
        assert_eq!(bar.autocomplete.selected(), Some(0));
        assert!(
            autocomplete_frame(
                &ctx,
                &mut bar,
                &location,
                &vfs,
                vec![Event::Key {
                    key: Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                t1
            )
            .is_none()
        );
        // Фокус остаётся в поле после принятия подсказки по Enter.
        let field_id = Id::unique(("mc-location-field", 0));
        assert!(ctx.memory(|memory| memory.has_focus(field_id)));
        assert_eq!(bar.text(), format!("{}/alpha/", dir.path().to_str().expect("utf8")));
        assert!(!bar.autocomplete.visible());
        assert_eq!(
            bar.autocomplete.pending_at(),
            Some(t1 + crate::autocomplete::POPUP_DELAY_AFTER_ACCEPTING_LIST_ITEM)
        );
    }

    #[test]
    fn show__autocomplete_popup_double_click__accepts_item() {
        use mc_testkit::TempDir;

        let dir = TempDir::new("gui-location-autocomplete-click").expect("temp dir");
        std::fs::create_dir(dir.path().join("alpha")).expect("mkdir");
        let vfs = Vfs::new();
        let location = url(dir.path().to_str().expect("utf8"));
        let mut bar = LocationBar::new(&location);
        let ctx = Context::default();
        let t0 = Instant::now();
        let area = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 200.0));
        let frame = |ctx: &Context,
                     bar: &mut LocationBar,
                     events: Vec<Event>,
                     now: Instant|
         -> Option<LocationAction> {
            let input = RawInput { screen_rect: Some(area), events, ..Default::default() };
            let mut action = None;
            let field_id = Id::unique(("mc-location-field", 0));
            ctx.run_ui(input, |ui| {
                ui.ctx().memory_mut(|memory| memory.request_focus(field_id));
                action =
                    bar.show(ui, rect(), &location, &vfs, palette(), 0, false, false, false, now);
            })
            .drop_without_applying_deltas();
            action
        };
        // Ввод "/a" открывает список после задержки 1500 мс.
        assert!(frame(&ctx, &mut bar, vec![Event::Text("/a".to_owned())], t0).is_none());
        let t1 = t0 + crate::autocomplete::POPUP_DELAY_AT_TEXT_INSERTION;
        assert!(frame(&ctx, &mut bar, Vec::new(), t1).is_none());
        assert!(bar.autocomplete.visible());
        // Двойной клик по первой подсказке в списке — `acceptListItem`.
        let field = BarLayout::new(rect()).field;
        let pos = Pos2::new(field.min.x + 20.0, field.max.y + 3.0 + AUTOCOMPLETE_ROW_HEIGHT / 2.0);
        let _ = frame(&ctx, &mut bar, vec![Event::PointerMoved(pos)], t1);
        for _ in 0..2 {
            let _ = frame(
                &ctx,
                &mut bar,
                vec![Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                }],
                t1,
            );
            let _ = frame(
                &ctx,
                &mut bar,
                vec![Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                }],
                t1,
            );
        }
        assert_eq!(bar.text(), format!("{}/alpha/", dir.path().to_str().expect("utf8")));
        assert!(!bar.autocomplete.visible());
        let field_id = Id::unique(("mc-location-field", 0));
        assert!(ctx.memory(|memory| memory.has_focus(field_id)));
    }

    #[test]
    fn show__autocomplete_controls__escape_down_ctrl_space_and_left() {
        use mc_testkit::TempDir;

        let dir = TempDir::new("gui-location-autocomplete-ctl").expect("temp dir");
        std::fs::write(dir.path().join("alpha.txt"), b"a").expect("write");
        std::fs::write(dir.path().join("beta.txt"), b"b").expect("write");
        let vfs = Vfs::new();
        let location = url(dir.path().to_str().expect("utf8"));
        let mut bar = LocationBar::new(&location);
        let ctx = Context::default();
        let now = Instant::now();
        // Ctrl+Space открывает список сразу.
        assert!(
            autocomplete_frame(
                &ctx,
                &mut bar,
                &location,
                &vfs,
                vec![
                    Event::ModifiersChanged(egui::Modifiers {
                        ctrl: true,
                        ..egui::Modifiers::NONE
                    }),
                    Event::Key {
                        key: Key::Space,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers { ctrl: true, ..egui::Modifiers::NONE },
                    },
                ],
                now
            )
            .is_none()
        );
        assert!(bar.autocomplete.visible());
        // PageDown/PageUp/Home/End/Up не паникуют.
        for key in [Key::PageDown, Key::PageUp, Key::End, Key::Home, Key::ArrowUp] {
            let _ = autocomplete_frame(
                &ctx,
                &mut bar,
                &location,
                &vfs,
                vec![Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                now,
            );
        }
        assert_eq!(bar.autocomplete.selected(), Some(0));
        // Стрелка влево скрывает список, не сбрасывая текст.
        let _ = autocomplete_frame(
            &ctx,
            &mut bar,
            &location,
            &vfs,
            vec![Event::Key {
                key: Key::ArrowLeft,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            now,
        );
        assert!(!bar.autocomplete.visible());
        // Повторный Ctrl+Space и Escape — список скрывается, Esc не сбрасывает
        // поле, пока список был открыт.
        let _ = autocomplete_frame(
            &ctx,
            &mut bar,
            &location,
            &vfs,
            vec![
                Event::ModifiersChanged(egui::Modifiers { ctrl: true, ..egui::Modifiers::NONE }),
                Event::Key {
                    key: Key::Space,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers { ctrl: true, ..egui::Modifiers::NONE },
                },
            ],
            now,
        );
        assert!(bar.autocomplete.visible());
        let _ = autocomplete_frame(
            &ctx,
            &mut bar,
            &location,
            &vfs,
            vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            now,
        );
        assert!(!bar.autocomplete.visible());
        assert_ne!(bar.text(), "");
    }

    #[test]
    fn set_font__updates_font_and_renders() {
        let ctx = Context::default();
        let vfs = Vfs::new();
        let location = vfs.parse("/tmp").expect("url");
        let mut bar = LocationBar::new(&location);
        let font = FontId::monospace(14.0);
        bar.set_font(font.clone());
        assert_eq!(bar.font(), &font);
        let area = rect();
        let input = RawInput { screen_rect: Some(area), ..Default::default() };
        ctx.run_ui(input, |ui| {
            let _ = bar.show(
                ui,
                area,
                &location,
                &vfs,
                palette(),
                0,
                false,
                false,
                false,
                Instant::now(),
            );
        })
        .drop_without_applying_deltas();
    }
}
