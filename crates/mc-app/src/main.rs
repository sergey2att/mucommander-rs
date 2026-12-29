//! Точка входа GUI-приложения `mc-gui`.
//!
//! Здесь только обвязка `eframe`: инициализация логов, нативный рантайм
//! (`winit` + `wgpu`) и реализация `eframe::App`, делегирующая кадр в
//! [`mc_app::App::show`]. Логика каркаса и её тесты — в библиотеке `mc_app`.
#![forbid(unsafe_code)]

use std::io::Write;
use std::process::ExitCode;
use std::time::Instant;

/// Обёртка [`mc_app::App`] для `eframe::App`.
struct NativeApp(mc_app::App);

impl eframe::App for NativeApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.show(ui);
    }
}

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .with_writer(std::io::stderr)
        .without_time()
        .init();

    let started_at = Instant::now();
    let left = mc_app::initial_location();
    let right = left.clone();
    let result = eframe::run_native(
        mc_app::APP_NAME,
        mc_app::native_options(),
        Box::new(move |_cc| Ok(Box::new(NativeApp(mc_app::App::new(started_at, left, right))))),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            let _ = writeln!(std::io::stderr(), "mc-gui: {err}");
            ExitCode::FAILURE
        }
    }
}
