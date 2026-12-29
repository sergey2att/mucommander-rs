//! Геометрия горизонтального сплиттера двух панелей.
//!
//! Аналог `ui/layout/ProportionalSplitPane.java` (Java-оригинал, коммит `cb3d4df`):
//! хранится пропорциональная доля левой панели (`splitRatio`, по умолчанию 0.5),
//! при изменении размера окна доля сохраняется, при перетаскивании ручки
//! пересчитывается как `позиция / доступная ширина`. Дополнительно ширина
//! каждой панели ограничена снизу [`MIN_PANEL_WIDTH`].

use egui::{Pos2, Rect};

/// Минимальная ширина панели в логических пикселях.
pub const MIN_PANEL_WIDTH: f32 = 80.0;
/// Ширина ручки сплиттера в логических пикселях.
pub const HANDLE_WIDTH: f32 = 6.0;

/// Пропорциональный сплиттер: доля левой панели в диапазоне `0.0..=1.0`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Splitter {
    ratio: f32,
}

impl Default for Splitter {
    fn default() -> Self {
        Self { ratio: 0.5 }
    }
}

/// Прямоугольники левой панели, ручки и правой панели.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SplitLayout {
    /// Левая панель.
    pub left: Rect,
    /// Ручка сплиттера.
    pub handle: Rect,
    /// Правая панель.
    pub right: Rect,
}

impl Splitter {
    /// Создать сплиттер с долей `ratio` (`NaN`/бесконечность → 0.5, выход за
    /// диапазон — ограничение до `0.0..=1.0`).
    pub fn new(ratio: f32) -> Self {
        if ratio.is_finite() { Self { ratio: ratio.clamp(0.0, 1.0) } } else { Self::default() }
    }

    /// Текущая доля левой панели.
    pub const fn ratio(&self) -> f32 {
        self.ratio
    }

    /// Доступная ширина панелей (ширина области минус ручка).
    fn usable_width(area: Rect) -> f32 {
        (area.width() - HANDLE_WIDTH).max(0.0)
    }

    /// Допустимый диапазон доли для заданной ширины области: панели не уже
    /// [`MIN_PANEL_WIDTH`]. Если обе минимальные панели не помещаются, диапазон
    /// не ограничивается (окно слишком узкое для минимума).
    fn ratio_bounds(area: Rect) -> (f32, f32) {
        let usable = Self::usable_width(area);
        if usable <= 0.0 || usable < 2.0 * MIN_PANEL_WIDTH {
            (0.0, 1.0)
        } else {
            let min_ratio = MIN_PANEL_WIDTH / usable;
            (min_ratio, 1.0 - min_ratio)
        }
    }

    /// Разложить область на левую панель, ручку и правую панель.
    ///
    /// Доля ограничивается допустимым диапазоном только для раскладки:
    /// сохранённая доля не меняется, поэтому после расширения окна
    /// пропорции восстанавливаются.
    pub fn layout(&self, area: Rect) -> SplitLayout {
        let usable = Self::usable_width(area);
        let (min_ratio, max_ratio) = Self::ratio_bounds(area);
        let ratio = self.ratio.clamp(min_ratio, max_ratio);
        let left_width = (ratio * usable).clamp(0.0, usable);
        let handle_width = HANDLE_WIDTH.min(area.width());
        let left = Rect::from_min_max(area.min, Pos2::new(area.min.x + left_width, area.max.y));
        let handle = Rect::from_min_max(
            left.right_top(),
            Pos2::new((left.max.x + handle_width).min(area.max.x), area.max.y),
        );
        let right = Rect::from_min_max(handle.right_top(), area.max);
        SplitLayout { left, handle, right }
    }

    /// Перетащить ручку в позицию `pointer_x` (экранные координаты) внутри `area`.
    ///
    /// Новая доля — `(pointer_x - area.min.x) / доступная ширина`, ограниченная
    /// допустимым диапазоном; для слишком узкой области (доступная ширина 0)
    /// состояние не меняется.
    pub fn drag_to(&mut self, pointer_x: f32, area: Rect) {
        let usable = Self::usable_width(area);
        if usable <= 0.0 || !pointer_x.is_finite() {
            return;
        }
        let raw = ((pointer_x - area.min.x) / usable).clamp(0.0, 1.0);
        let (min_ratio, max_ratio) = Self::ratio_bounds(area);
        self.ratio = raw.clamp(min_ratio, max_ratio);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;

    fn area(width: f32) -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(width, 400.0))
    }

    #[test]
    fn default__ratio__half() {
        assert!((Splitter::default().ratio() - 0.5).abs() < f32::EPSILON);
    }

    #[test]
    fn new__non_finite_ratio__falls_back_to_half() {
        assert_eq!(Splitter::new(f32::NAN), Splitter::default());
        assert_eq!(Splitter::new(f32::INFINITY), Splitter::default());
    }

    #[test]
    fn new__out_of_range__clamped() {
        assert!((Splitter::new(-1.0).ratio()).abs() < f32::EPSILON);
        assert!((Splitter::new(2.0).ratio() - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn layout__default__halves_equal_and_handle_between() {
        let layout = Splitter::default().layout(area(806.0));
        assert!((layout.left.width() - 400.0).abs() < 0.01);
        assert!((layout.right.width() - 400.0).abs() < 0.01);
        assert!((layout.handle.width() - HANDLE_WIDTH).abs() < 0.01);
        assert_eq!(layout.left.max.x, layout.handle.min.x);
        assert_eq!(layout.handle.max.x, layout.right.min.x);
        assert_eq!(layout.left.min, area(806.0).min);
        assert_eq!(layout.right.max, area(806.0).max);
    }

    #[test]
    fn layout__extreme_ratio__clamped_to_min_panel_width() {
        let splitter = Splitter::new(0.0);
        let layout = splitter.layout(area(806.0));
        assert!((layout.left.width() - MIN_PANEL_WIDTH).abs() < 0.01);
        // Сохранённая доля не изменилась — после расширения окна вернётся.
        assert!(splitter.ratio().abs() < f32::EPSILON);
        let layout = Splitter::new(1.0).layout(area(806.0));
        assert!((layout.right.width() - MIN_PANEL_WIDTH).abs() < 0.01);
    }

    #[test]
    fn layout__narrow_area__min_width_not_enforced() {
        let layout = Splitter::default().layout(area(160.0));
        assert!((layout.left.width() - 77.0).abs() < 0.01);
        assert!((layout.right.width() - 77.0).abs() < 0.01);
    }

    #[test]
    fn layout__zero_width__empty_rects() {
        let layout = Splitter::default().layout(area(0.0));
        assert_eq!(layout.left.width(), 0.0);
        assert_eq!(layout.handle.width(), 0.0);
        assert_eq!(layout.right.width(), 0.0);
    }

    #[test]
    fn layout__width_smaller_than_handle__handle_clamped_to_area() {
        let layout = Splitter::default().layout(area(3.0));
        assert_eq!(layout.handle.width(), 3.0);
        assert!(layout.right.width() >= 0.0);
        assert!(
            (layout.left.width() + layout.handle.width() + layout.right.width() - 3.0).abs() < 0.01
        );
    }

    #[test]
    fn layout__resize__keeps_proportional_ratio() {
        let splitter = Splitter::new(0.25);
        let small = splitter.layout(area(406.0));
        let large = splitter.layout(area(806.0));
        assert!((small.left.width() - 100.0).abs() < 0.01);
        assert!((large.left.width() - 200.0).abs() < 0.01);
    }

    #[test]
    fn drag_to__middle__updates_ratio() {
        let mut splitter = Splitter::default();
        splitter.drag_to(200.0, area(806.0));
        assert!((splitter.ratio() - (200.0 / 800.0)).abs() < 0.001);
        assert!((splitter.layout(area(806.0)).left.width() - 200.0).abs() < 0.01);
    }

    #[test]
    fn drag_to__beyond_left_min__clamps_to_min_panel_width() {
        let mut splitter = Splitter::default();
        splitter.drag_to(-500.0, area(806.0));
        assert!((splitter.layout(area(806.0)).left.width() - MIN_PANEL_WIDTH).abs() < 0.01);
    }

    #[test]
    fn drag_to__beyond_right_min__clamps_to_min_panel_width() {
        let mut splitter = Splitter::default();
        splitter.drag_to(5000.0, area(806.0));
        assert!((splitter.layout(area(806.0)).right.width() - MIN_PANEL_WIDTH).abs() < 0.01);
    }

    #[test]
    fn drag_to__zero_width_area__state_unchanged() {
        let mut splitter = Splitter::new(0.3);
        splitter.drag_to(10.0, area(0.0));
        assert!((splitter.ratio() - 0.3).abs() < f32::EPSILON);
    }

    #[test]
    fn drag_to__non_finite_pointer__state_unchanged() {
        let mut splitter = Splitter::new(0.3);
        splitter.drag_to(f32::NAN, area(806.0));
        assert!((splitter.ratio() - 0.3).abs() < f32::EPSILON);
    }
}
