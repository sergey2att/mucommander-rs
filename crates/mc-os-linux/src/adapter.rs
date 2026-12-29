//! Определение рабочего стола Linux/Unix и адаптеры GNOME/KDE/Xfce
//! (`LinuxOperatingSystemServiceProvider`, `Configured*`/`Guessed*` адаптеры
//! Java-оригинала).
//!
//! Порядок проверки повторяет `DesktopManager`: адаптеры регистрируются в
//! порядке провайдера и опрашиваются с конца, поэтому `ConfiguredGnome`
//! проверяется первым, `GuessedXfce` — последним перед `DefaultDesktopAdapter`.
//! «Configured» адаптеры ориентируются на переменные окружения, «guessed» —
//! на наличие команд (`gvfs-open`, `gnome-open`, `exo-open`, `kfmclient`,
//! `kioclient`, `kioclient5`). В отличие от Java `ProcessRunner.execute`
//! команда не запускается: [`SystemProbe::command_exists`] ищет исполняемый
//! файл в `PATH` (без побочных эффектов).

use std::sync::Arc;

use mc_command::{
    AssociationFilter, CMD_OPENER_ALIAS, Command, CommandRegistry, CommandType, EXE_OPENER_ALIAS,
    FILE_MANAGER_ALIAS, FILE_OPENER_ALIAS, URL_OPENER_ALIAS,
};
use mc_os_api::{
    DEFAULT_MULTI_CLICK_INTERVAL, DEFAULT_UNIX_SHELL, DesktopAdapter, DesktopError, TrashProvider,
};
use mc_vfs::FileHandle;

use crate::config::{
    gconftool_multi_click_interval, gsettings_multi_click_interval, kde_multi_click_interval,
};
use crate::probe::SystemProbe;
use crate::trash::FreedesktopTrashProvider;

/// Возможный адаптер рабочего стола Linux/Unix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LinuxDesktopKind {
    /// Настроенный GNOME (`DESKTOP_SESSION`, `XDG_CURRENT_DESKTOP`,
    /// `GNOME_DESKTOP_SESSION_ID`).
    Gnome,
    /// GNOME, определённый по наличию `gvfs-open`/`gnome-open`.
    GnomeGuessed,
    /// Настроенный KDE 3 (`KDE_FULL_SESSION`).
    Kde3,
    /// KDE 3, определённый по `kfmclient`.
    Kde3Guessed,
    /// Настроенный KDE 4 (`KDE_SESSION_VERSION`).
    Kde4,
    /// KDE 4, определённый по `kioclient`.
    Kde4Guessed,
    /// Настроенный KDE 5 (`KDE_SESSION_VERSION=5`).
    Kde5,
    /// KDE 5, определённый по `kioclient5`.
    Kde5Guessed,
    /// Настроенный Xfce (`XDG_CURRENT_DESKTOP=xfce`/`xfce4`).
    Xfce,
    /// Xfce, определённый по `exo-open`.
    XfceGuessed,
}

/// Порядок опроса адаптеров (высший приоритет — первый): обратный порядку
/// регистрации `LinuxOperatingSystemServiceProvider` и `DesktopManager`.
pub const PRIORITY_ORDER: [LinuxDesktopKind; 10] = [
    LinuxDesktopKind::Gnome,
    LinuxDesktopKind::Kde5,
    LinuxDesktopKind::Kde4,
    LinuxDesktopKind::Kde3,
    LinuxDesktopKind::Xfce,
    LinuxDesktopKind::GnomeGuessed,
    LinuxDesktopKind::Kde5Guessed,
    LinuxDesktopKind::Kde4Guessed,
    LinuxDesktopKind::Kde3Guessed,
    LinuxDesktopKind::XfceGuessed,
];

impl LinuxDesktopKind {
    /// Имя адаптера (`toString` Java-оригинала).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Gnome => "Gnome Desktop",
            Self::GnomeGuessed => "Gnome Desktop (guessed)",
            Self::Kde3 => "KDE 3 Desktop",
            Self::Kde3Guessed => "KDE 3 Desktop (guessed)",
            Self::Kde4 => "KDE 4 Desktop",
            Self::Kde4Guessed => "KDE 4 Desktop (guessed)",
            Self::Kde5 => "KDE 5 Desktop",
            Self::Kde5Guessed => "KDE 5 Desktop (guessed)",
            Self::Xfce => "Xfce Desktop",
            Self::XfceGuessed => "Xfce Desktop (guessed)",
        }
    }

    /// Определён ли адаптер «угадыванием» по команде, а не по окружению.
    #[must_use]
    pub const fn is_guessed(self) -> bool {
        matches!(
            self,
            Self::GnomeGuessed
                | Self::Kde3Guessed
                | Self::Kde4Guessed
                | Self::Kde5Guessed
                | Self::XfceGuessed
        )
    }

    /// Относится ли адаптер к GNOME.
    #[must_use]
    pub const fn is_gnome(self) -> bool {
        matches!(self, Self::Gnome | Self::GnomeGuessed)
    }

    /// Относится ли адаптер к KDE (любой версии).
    #[must_use]
    pub const fn is_kde(self) -> bool {
        matches!(
            self,
            Self::Kde3
                | Self::Kde3Guessed
                | Self::Kde4
                | Self::Kde4Guessed
                | Self::Kde5
                | Self::Kde5Guessed
        )
    }

    /// Относится ли адаптер к Xfce.
    #[must_use]
    pub const fn is_xfce(self) -> bool {
        matches!(self, Self::Xfce | Self::XfceGuessed)
    }

    /// Имя файлового менеджера (`getFileManagerName`/константы Java).
    #[must_use]
    pub const fn file_manager_name(self) -> &'static str {
        match self {
            Self::Gnome | Self::GnomeGuessed => "Nautilus",
            Self::Kde3 | Self::Kde3Guessed => "Konqueror",
            Self::Kde4 | Self::Kde4Guessed => "Dolphin",
            Self::Kde5 | Self::Kde5Guessed => "Dolphin 5",
            Self::Xfce | Self::XfceGuessed => "Thunar",
        }
    }
}

/// Проверяет доступность адаптера `kind` на окружении `probe`.
#[must_use]
pub fn adapter_is_available(kind: LinuxDesktopKind, probe: &dyn SystemProbe) -> bool {
    match kind {
        LinuxDesktopKind::Gnome => gnome_configured_available(probe),
        LinuxDesktopKind::GnomeGuessed => gnome_guessed_opener(probe).is_some(),
        LinuxDesktopKind::Kde3 => env_non_empty(probe, "KDE_FULL_SESSION"),
        LinuxDesktopKind::Kde3Guessed => probe.command_exists("kfmclient"),
        LinuxDesktopKind::Kde4 => env_non_empty(probe, "KDE_SESSION_VERSION"),
        LinuxDesktopKind::Kde4Guessed => probe.command_exists("kioclient"),
        LinuxDesktopKind::Kde5 => probe.env("KDE_SESSION_VERSION").as_deref() == Some("5"),
        LinuxDesktopKind::Kde5Guessed => probe.command_exists("kioclient5"),
        LinuxDesktopKind::Xfce => xfce_configured_available(probe),
        LinuxDesktopKind::XfceGuessed => probe.command_exists("exo-open"),
    }
}

fn env_non_empty(probe: &dyn SystemProbe, name: &str) -> bool {
    probe.env(name).is_some_and(|value| !value.trim().is_empty())
}

fn gnome_configured_available(probe: &dyn SystemProbe) -> bool {
    if probe
        .env("DESKTOP_SESSION")
        .as_deref()
        .is_some_and(|value| value.eq_ignore_ascii_case("gnome"))
    {
        return true;
    }
    if let Some(desktop) = probe.env("XDG_CURRENT_DESKTOP") {
        let desktop = desktop.to_lowercase();
        if desktop.contains("gnome") || desktop.contains("unity") {
            return true;
        }
    }
    env_non_empty(probe, "GNOME_DESKTOP_SESSION_ID")
}

fn xfce_configured_available(probe: &dyn SystemProbe) -> bool {
    probe.env("XDG_CURRENT_DESKTOP").is_some_and(|desktop| {
        let desktop = desktop.to_lowercase();
        desktop == "xfce" || desktop == "xfce4"
    })
}

fn gnome_guessed_opener(probe: &dyn SystemProbe) -> Option<&'static str> {
    if probe.command_exists("gvfs-open") {
        Some("gvfs-open")
    } else if probe.command_exists("gnome-open") {
        Some("gnome-open")
    } else {
        None
    }
}

fn gnome_configured_opener(probe: &dyn SystemProbe) -> &'static str {
    gnome_guessed_opener(probe).unwrap_or("xdg-open")
}

const fn kde_base_command(kind: LinuxDesktopKind) -> &'static str {
    match kind {
        LinuxDesktopKind::Kde3 | LinuxDesktopKind::Kde3Guessed => "kfmclient",
        LinuxDesktopKind::Kde4 | LinuxDesktopKind::Kde4Guessed => "kioclient",
        LinuxDesktopKind::Kde5 | LinuxDesktopKind::Kde5Guessed => "kioclient5",
        _ => "",
    }
}

/// Адаптер рабочего стола Linux/Unix (GNOME/KDE/Xfce).
///
/// Параметры (команда открытия GNOME и интервал multi-click) вычисляются при
/// создании из [`SystemProbe`]; [`DesktopAdapter::init`] регистрирует команды и
/// ассоциации в переданном [`CommandRegistry`].
#[derive(Debug, Clone)]
pub struct LinuxDesktopAdapter {
    kind: LinuxDesktopKind,
    available: bool,
    file_opener: Option<String>,
    multi_click_interval: i32,
}

impl LinuxDesktopAdapter {
    /// Определяет первый доступный адаптер в порядке [`PRIORITY_ORDER`].
    #[must_use]
    pub fn detect(probe: &dyn SystemProbe) -> Option<Self> {
        PRIORITY_ORDER
            .into_iter()
            .find(|kind| adapter_is_available(*kind, probe))
            .map(|kind| Self::from_kind(kind, probe))
    }

    /// Создаёт адаптер заданного вида и определяет его параметры по `probe`
    /// (доступность сохраняется в [`DesktopAdapter::is_available`]).
    #[must_use]
    pub fn from_kind(kind: LinuxDesktopKind, probe: &dyn SystemProbe) -> Self {
        let available = adapter_is_available(kind, probe);
        let file_opener = if kind == LinuxDesktopKind::Gnome {
            Some(gnome_configured_opener(probe).to_owned())
        } else if kind == LinuxDesktopKind::GnomeGuessed {
            gnome_guessed_opener(probe).map(str::to_owned)
        } else {
            None
        };
        let multi_click_interval = if kind.is_gnome() {
            gsettings_multi_click_interval(probe)
                .or_else(|| gconftool_multi_click_interval(probe))
                .unwrap_or(DEFAULT_MULTI_CLICK_INTERVAL)
        } else if kind.is_kde() {
            kde_multi_click_interval(probe).unwrap_or(DEFAULT_MULTI_CLICK_INTERVAL)
        } else {
            DEFAULT_MULTI_CLICK_INTERVAL
        };
        Self { kind, available, file_opener, multi_click_interval }
    }

    /// Вид адаптера.
    #[must_use]
    pub const fn kind(&self) -> LinuxDesktopKind {
        self.kind
    }

    fn gnome_opener(&self) -> &str {
        self.file_opener.as_deref().unwrap_or("xdg-open")
    }

    fn register_commands(&self, registry: &mut CommandRegistry) -> Result<(), DesktopError> {
        match self.kind {
            LinuxDesktopKind::Gnome | LinuxDesktopKind::GnomeGuessed => {
                let file_opener = format!("{} $f", self.gnome_opener());
                register_command(registry, FILE_OPENER_ALIAS, &file_opener, None);
                register_command(registry, URL_OPENER_ALIAS, &file_opener, None);
                register_command(registry, EXE_OPENER_ALIAS, "$f", None);
                register_command(
                    registry,
                    FILE_MANAGER_ALIAS,
                    &file_opener,
                    Some(self.kind.file_manager_name()),
                );
                register_command(
                    registry,
                    CMD_OPENER_ALIAS,
                    "gnome-terminal --working-directory $f",
                    None,
                );
                let filter = AssociationFilter::mask("[^.]+", true)?;
                registry.register_default_association(EXE_OPENER_ALIAS, filter)?;
            }
            LinuxDesktopKind::Xfce | LinuxDesktopKind::XfceGuessed => {
                register_command(registry, FILE_OPENER_ALIAS, "exo-open $f", None);
                register_command(registry, URL_OPENER_ALIAS, "exo-open $f", None);
                register_command(registry, EXE_OPENER_ALIAS, "$f", None);
                register_command(
                    registry,
                    FILE_MANAGER_ALIAS,
                    "exo-open $f",
                    Some(self.kind.file_manager_name()),
                );
                register_command(
                    registry,
                    CMD_OPENER_ALIAS,
                    "xfce4-terminal --default-working-directory $f",
                    None,
                );
            }
            _ => {
                let base = kde_base_command(self.kind);
                let exec_command = format!("{base} exec $f");
                register_command(registry, FILE_OPENER_ALIAS, &exec_command, None);
                register_command(registry, URL_OPENER_ALIAS, &exec_command, None);
                register_command(
                    registry,
                    FILE_MANAGER_ALIAS,
                    &exec_command,
                    Some(self.kind.file_manager_name()),
                );
                register_command(registry, CMD_OPENER_ALIAS, "konsole --workdir $f", None);
            }
        }
        Ok(())
    }
}

fn register_command(
    registry: &mut CommandRegistry,
    alias: &str,
    command: &str,
    display_name: Option<&str>,
) {
    let mut built = Command::with_type(alias, command, CommandType::System);
    if let Some(display_name) = display_name {
        built = built.with_display_name(display_name);
    }
    registry.register_default_command(built);
}

impl DesktopAdapter for LinuxDesktopAdapter {
    fn name(&self) -> &'static str {
        self.kind.name()
    }

    fn is_available(&self) -> bool {
        self.available
    }

    fn init(&mut self, registry: &mut CommandRegistry, install: bool) -> Result<(), DesktopError> {
        let _ = install;
        self.register_commands(registry)
    }

    fn multi_click_interval(&self) -> i32 {
        self.multi_click_interval
    }

    fn default_shell(&self) -> &'static str {
        DEFAULT_UNIX_SHELL
    }

    fn is_application(&self, _file: &FileHandle) -> bool {
        // В Java Linux-адаптеры не переопределяют DefaultDesktopAdapter.isApplication.
        false
    }

    fn trash_provider(&self) -> Option<Arc<dyn TrashProvider>> {
        Some(Arc::new(FreedesktopTrashProvider::for_user(self.kind)))
    }

    fn is_forward_mouse_button(&self, button: u8) -> bool {
        button == 7
    }

    fn is_back_mouse_button(&self, button: u8) -> bool {
        button == 6
    }
}

#[cfg(test)]
mod tests {
    use mc_testkit::TempDir;
    use mc_vfs::{FileHandle, FileUrl, SchemeRegistry};
    use mc_vfs_local::{LocalFile, LocalProtocolProvider};

    use super::*;
    use crate::test_support::MockProbe;

    fn registry() -> SchemeRegistry {
        let mut registry = SchemeRegistry::with_builtin_handlers("");
        LocalProtocolProvider::register(&mut registry);
        registry
    }

    fn local(path: &std::path::Path) -> FileHandle {
        let file = LocalFile::from_path(path.to_str().expect("utf-8")).expect("local");
        FileHandle::new(Arc::new(file))
    }

    fn temp_registry(dir: &TempDir) -> CommandRegistry {
        CommandRegistry::new(dir.path())
    }

    #[test]
    fn kind_metadata__all_kinds__names_and_groups_match_java() {
        for kind in PRIORITY_ORDER {
            assert_ne!(kind.name(), "");
            assert_eq!(
                kind.is_gnome(),
                matches!(kind, LinuxDesktopKind::Gnome | LinuxDesktopKind::GnomeGuessed)
            );
            assert_eq!(
                kind.is_xfce(),
                matches!(kind, LinuxDesktopKind::Xfce | LinuxDesktopKind::XfceGuessed)
            );
            assert_eq!(kind.is_guessed(), kind.name().ends_with("(guessed)"), "{kind:?}");
            assert_ne!(kind.file_manager_name(), "");
        }
        assert!(LinuxDesktopKind::Kde3.is_kde());
        assert!(LinuxDesktopKind::Kde4Guessed.is_kde());
        assert!(LinuxDesktopKind::Kde5.is_kde());
        assert!(!LinuxDesktopKind::Xfce.is_kde());
        assert_eq!(LinuxDesktopKind::Gnome.name(), "Gnome Desktop");
        assert_eq!(LinuxDesktopKind::Kde3.file_manager_name(), "Konqueror");
        assert_eq!(LinuxDesktopKind::Kde4.file_manager_name(), "Dolphin");
        assert_eq!(LinuxDesktopKind::Kde5.file_manager_name(), "Dolphin 5");
        assert_eq!(LinuxDesktopKind::XfceGuessed.name(), "Xfce Desktop (guessed)");
    }

    #[test]
    fn adapter_is_available__configured_env_cases__match_java() {
        let cases: [(MockProbe, LinuxDesktopKind, bool); 10] = [
            (MockProbe::default().env("DESKTOP_SESSION", "GNOME"), LinuxDesktopKind::Gnome, true),
            (
                MockProbe::default().env("XDG_CURRENT_DESKTOP", "ubuntu:GNOME"),
                LinuxDesktopKind::Gnome,
                true,
            ),
            (
                MockProbe::default().env("XDG_CURRENT_DESKTOP", "Unity"),
                LinuxDesktopKind::Gnome,
                true,
            ),
            (
                MockProbe::default().env("GNOME_DESKTOP_SESSION_ID", "  ubuntu "),
                LinuxDesktopKind::Gnome,
                true,
            ),
            (MockProbe::default().env("KDE_FULL_SESSION", "true"), LinuxDesktopKind::Kde3, true),
            (MockProbe::default().env("KDE_SESSION_VERSION", "4"), LinuxDesktopKind::Kde4, true),
            (MockProbe::default().env("KDE_SESSION_VERSION", "5"), LinuxDesktopKind::Kde4, true),
            (MockProbe::default().env("KDE_SESSION_VERSION", "5"), LinuxDesktopKind::Kde5, true),
            (
                MockProbe::default().env("XDG_CURRENT_DESKTOP", "XFCE4"),
                LinuxDesktopKind::Xfce,
                true,
            ),
            (MockProbe::default().env("XDG_CURRENT_DESKTOP", "xfce"), LinuxDesktopKind::Xfce, true),
        ];
        for (probe, kind, expected) in cases {
            assert_eq!(adapter_is_available(kind, &probe), expected, "{kind:?} {probe:?}");
        }
        let empty = MockProbe::default()
            .env("DESKTOP_SESSION", "kde")
            .env("XDG_CURRENT_DESKTOP", "plasma")
            .env("GNOME_DESKTOP_SESSION_ID", " ")
            .env("KDE_FULL_SESSION", " ")
            .env("KDE_SESSION_VERSION", " 5");
        for kind in PRIORITY_ORDER {
            if matches!(
                kind,
                LinuxDesktopKind::GnomeGuessed
                    | LinuxDesktopKind::XfceGuessed
                    | LinuxDesktopKind::Kde3Guessed
                    | LinuxDesktopKind::Kde4Guessed
                    | LinuxDesktopKind::Kde5Guessed
            ) {
                assert!(!adapter_is_available(kind, &empty), "{kind:?}");
            }
        }
        assert!(!adapter_is_available(LinuxDesktopKind::Gnome, &empty));
        assert!(!adapter_is_available(LinuxDesktopKind::Xfce, &empty));
        assert!(!adapter_is_available(LinuxDesktopKind::Kde3, &empty));
        // KDE 4 в Java проверяет непустоту KDE_SESSION_VERSION без разбора числа.
        assert!(adapter_is_available(LinuxDesktopKind::Kde4, &empty));
        assert!(!adapter_is_available(LinuxDesktopKind::Kde5, &empty));
        let no_kde_session = MockProbe::default()
            .env("DESKTOP_SESSION", "kde")
            .env("XDG_CURRENT_DESKTOP", "plasma")
            .env("GNOME_DESKTOP_SESSION_ID", " ");
        assert!(!adapter_is_available(LinuxDesktopKind::Kde4, &no_kde_session));
        assert!(adapter_is_available(
            LinuxDesktopKind::Kde5,
            &MockProbe::default().env("KDE_SESSION_VERSION", "5")
        ));
        assert!(!adapter_is_available(
            LinuxDesktopKind::Kde5,
            &MockProbe::default().env("KDE_SESSION_VERSION", "6")
        ));
    }

    #[test]
    fn adapter_is_available__guessed_commands__match_java() {
        for (kind, command) in [
            (LinuxDesktopKind::GnomeGuessed, "gvfs-open"),
            (LinuxDesktopKind::GnomeGuessed, "gnome-open"),
            (LinuxDesktopKind::Kde3Guessed, "kfmclient"),
            (LinuxDesktopKind::Kde4Guessed, "kioclient"),
            (LinuxDesktopKind::Kde5Guessed, "kioclient5"),
            (LinuxDesktopKind::XfceGuessed, "exo-open"),
        ] {
            let probe = MockProbe::default().command(command);
            assert!(adapter_is_available(kind, &probe), "{kind:?} {command}");
        }
        let none = MockProbe::default();
        assert!(!adapter_is_available(LinuxDesktopKind::GnomeGuessed, &none));
        assert!(!adapter_is_available(LinuxDesktopKind::Kde3Guessed, &none));
        assert!(!adapter_is_available(LinuxDesktopKind::Kde4Guessed, &none));
        assert!(!adapter_is_available(LinuxDesktopKind::Kde5Guessed, &none));
        assert!(!adapter_is_available(LinuxDesktopKind::XfceGuessed, &none));
    }

    #[test]
    fn detect__priority_cases__picks_highest_priority_adapter() {
        let all_env = MockProbe::default()
            .env("DESKTOP_SESSION", "gnome")
            .env("KDE_SESSION_VERSION", "5")
            .env("KDE_FULL_SESSION", "true")
            .env("XDG_CURRENT_DESKTOP", "xfce4")
            .command("kfmclient")
            .command("kioclient")
            .command("kioclient5")
            .command("gvfs-open")
            .command("gnome-open")
            .command("exo-open");
        assert_eq!(
            LinuxDesktopAdapter::detect(&all_env).expect("gnome").kind(),
            LinuxDesktopKind::Gnome
        );

        let kde5 = MockProbe::default().env("KDE_SESSION_VERSION", "5");
        assert_eq!(
            LinuxDesktopAdapter::detect(&kde5).expect("kde5").kind(),
            LinuxDesktopKind::Kde5
        );

        let kde4 = MockProbe::default().env("KDE_SESSION_VERSION", "4");
        assert_eq!(
            LinuxDesktopAdapter::detect(&kde4).expect("kde4").kind(),
            LinuxDesktopKind::Kde4
        );

        let kde3 = MockProbe::default().env("KDE_FULL_SESSION", "true");
        assert_eq!(
            LinuxDesktopAdapter::detect(&kde3).expect("kde3").kind(),
            LinuxDesktopKind::Kde3
        );

        let xfce = MockProbe::default().env("XDG_CURRENT_DESKTOP", "xfce");
        assert_eq!(
            LinuxDesktopAdapter::detect(&xfce).expect("xfce").kind(),
            LinuxDesktopKind::Xfce
        );

        let guessed_gnome = MockProbe::default().command("gnome-open").command("kioclient5");
        assert_eq!(
            LinuxDesktopAdapter::detect(&guessed_gnome).expect("guessed gnome").kind(),
            LinuxDesktopKind::GnomeGuessed
        );
        let guessed_kde5 = MockProbe::default().command("kioclient5").command("kioclient");
        assert_eq!(
            LinuxDesktopAdapter::detect(&guessed_kde5).expect("guessed kde5").kind(),
            LinuxDesktopKind::Kde5Guessed
        );
        let guessed_kde4 = MockProbe::default().command("kioclient").command("kfmclient");
        assert_eq!(
            LinuxDesktopAdapter::detect(&guessed_kde4).expect("guessed kde4").kind(),
            LinuxDesktopKind::Kde4Guessed
        );
        let guessed_kde3 = MockProbe::default().command("kfmclient").command("exo-open");
        assert_eq!(
            LinuxDesktopAdapter::detect(&guessed_kde3).expect("guessed kde3").kind(),
            LinuxDesktopKind::Kde3Guessed
        );
        let guessed_xfce = MockProbe::default().command("exo-open");
        assert_eq!(
            LinuxDesktopAdapter::detect(&guessed_xfce).expect("guessed xfce").kind(),
            LinuxDesktopKind::XfceGuessed
        );
        assert!(LinuxDesktopAdapter::detect(&MockProbe::default()).is_none());
    }

    #[test]
    fn from_kind__gnome_opener_and_intervals__derived_from_probe() {
        let gsettings = MockProbe::default().env("DESKTOP_SESSION", "gnome").command_output(
            "gsettings",
            &[
                "get",
                crate::config::GSETTINGS_MOUSE_PATH,
                crate::config::GSETTINGS_DOUBLE_CLICK_KEY,
            ],
            Some("350\n"),
        );
        let gnome = LinuxDesktopAdapter::from_kind(LinuxDesktopKind::Gnome, &gsettings);
        assert!(gnome.is_available());
        assert_eq!(gnome.gnome_opener(), "xdg-open");
        assert_eq!(gnome.multi_click_interval(), 350);
        let both = gsettings.command("gvfs-open").command("gnome-open");
        assert_eq!(
            LinuxDesktopAdapter::from_kind(LinuxDesktopKind::Gnome, &both).gnome_opener(),
            "gvfs-open"
        );
        let only_gnome_open = MockProbe::default().command("gnome-open");
        assert_eq!(
            LinuxDesktopAdapter::from_kind(LinuxDesktopKind::Gnome, &only_gnome_open)
                .gnome_opener(),
            "gnome-open"
        );
        assert_eq!(
            LinuxDesktopAdapter::from_kind(LinuxDesktopKind::GnomeGuessed, &only_gnome_open)
                .gnome_opener(),
            "gnome-open"
        );
        let guessed_without_command =
            LinuxDesktopAdapter::from_kind(LinuxDesktopKind::GnomeGuessed, &MockProbe::default());
        assert!(!guessed_without_command.is_available());
        assert_eq!(guessed_without_command.gnome_opener(), "xdg-open");

        let gconf = MockProbe::default().command_output(
            "gconf", /* ключ не используется */
            &[],
            None,
        );
        let _ = gconf;
        let gconf = MockProbe::default().command_output(
            "gconftool",
            &["-g", crate::config::GCONFTOOL_DOUBLE_CLICK_KEY],
            Some("420"),
        );
        assert_eq!(
            LinuxDesktopAdapter::from_kind(LinuxDesktopKind::Gnome, &gconf).multi_click_interval(),
            420
        );
        assert_eq!(
            LinuxDesktopAdapter::from_kind(LinuxDesktopKind::Gnome, &MockProbe::default())
                .multi_click_interval(),
            500
        );

        let kde = MockProbe::default().command_output(
            "kreadconfig",
            &["--key", crate::config::KDE_DOUBLE_CLICK_KEY],
            Some("600"),
        );
        assert_eq!(
            LinuxDesktopAdapter::from_kind(LinuxDesktopKind::Kde5, &kde).multi_click_interval(),
            600
        );
        assert_eq!(
            LinuxDesktopAdapter::from_kind(LinuxDesktopKind::Kde3, &MockProbe::default())
                .multi_click_interval(),
            500
        );
        assert_eq!(
            LinuxDesktopAdapter::from_kind(LinuxDesktopKind::Xfce, &MockProbe::default())
                .multi_click_interval(),
            500
        );
    }

    fn assert_registered(registry: &CommandRegistry, alias: &str, command: &str, display: &str) {
        let found = registry.get_command_for_alias(alias).expect(alias);
        assert_eq!(found.command(), command, "{alias}");
        assert_eq!(found.display_name(), display, "{alias}");
        assert_eq!(found.command_type(), CommandType::System);
    }

    #[test]
    fn init__gnome_commands_and_association__registered() {
        let dir = TempDir::new("os-linux-gnome-init").expect("temp dir");
        let probe = MockProbe::default().command("gvfs-open");
        let mut adapter = LinuxDesktopAdapter::from_kind(LinuxDesktopKind::Gnome, &probe);
        let mut registry = temp_registry(&dir);
        adapter.init(&mut registry, true).expect("init");
        assert_registered(&registry, FILE_OPENER_ALIAS, "gvfs-open $f", "open");
        assert_registered(&registry, URL_OPENER_ALIAS, "gvfs-open $f", "openURL");
        assert_registered(&registry, EXE_OPENER_ALIAS, "$f", "openEXE");
        assert_registered(&registry, FILE_MANAGER_ALIAS, "gvfs-open $f", "Nautilus");
        assert_registered(
            &registry,
            CMD_OPENER_ALIAS,
            "gnome-terminal --working-directory $f",
            "openCmd",
        );
        std::fs::write(dir.path().join("script"), b"").expect("write");
        std::fs::write(dir.path().join("doc.txt"), b"").expect("write");
        let script = local(&dir.path().join("script"));
        let doc = local(&dir.path().join("doc.txt"));
        assert_eq!(
            registry.get_command_for_file(&script, false).map(|cmd| cmd.alias().to_owned()),
            Some(EXE_OPENER_ALIAS.to_owned())
        );
        assert_eq!(
            registry.get_command_for_file(&doc, false).map(|cmd| cmd.alias().to_owned()),
            Some(FILE_OPENER_ALIAS.to_owned())
        );
    }

    #[test]
    fn init__xfce_and_kde_commands__registered() {
        let dir = TempDir::new("os-linux-xfce-init").expect("temp dir");
        let mut adapter = LinuxDesktopAdapter::from_kind(
            LinuxDesktopKind::XfceGuessed,
            &MockProbe::default().command("exo-open"),
        );
        let mut registry = temp_registry(&dir);
        adapter.init(&mut registry, false).expect("xfce init");
        assert_registered(&registry, FILE_OPENER_ALIAS, "exo-open $f", "open");
        assert_registered(&registry, URL_OPENER_ALIAS, "exo-open $f", "openURL");
        assert_registered(&registry, EXE_OPENER_ALIAS, "$f", "openEXE");
        assert_registered(&registry, FILE_MANAGER_ALIAS, "exo-open $f", "Thunar");
        assert_registered(
            &registry,
            CMD_OPENER_ALIAS,
            "xfce4-terminal --default-working-directory $f",
            "openCmd",
        );

        for (kind, base, manager) in [
            (LinuxDesktopKind::Kde3, "kfmclient", "Konqueror"),
            (LinuxDesktopKind::Kde4Guessed, "kioclient", "Dolphin"),
            (LinuxDesktopKind::Kde5, "kioclient5", "Dolphin 5"),
        ] {
            let dir = TempDir::new("os-linux-kde-init").expect("temp dir");
            let mut adapter = LinuxDesktopAdapter::from_kind(kind, &MockProbe::default());
            let mut registry = temp_registry(&dir);
            adapter.init(&mut registry, true).expect("kde init");
            let exec = format!("{base} exec $f");
            assert_registered(&registry, FILE_OPENER_ALIAS, &exec, "open");
            assert_registered(&registry, URL_OPENER_ALIAS, &exec, "openURL");
            assert_registered(&registry, FILE_MANAGER_ALIAS, &exec, manager);
            assert_registered(&registry, CMD_OPENER_ALIAS, "konsole --workdir $f", "openCmd");
            assert!(registry.get_command_for_alias(EXE_OPENER_ALIAS).is_none());
        }
    }

    #[test]
    fn adapter_contract__misc_methods__match_linux_java() {
        let adapter = LinuxDesktopAdapter::from_kind(LinuxDesktopKind::Xfce, &MockProbe::default());
        assert_eq!(adapter.kind(), LinuxDesktopKind::Xfce);
        assert_eq!(adapter.name(), "Xfce Desktop");
        assert_eq!(adapter.default_shell(), DEFAULT_UNIX_SHELL);
        let dummy = FileHandle::new(Arc::new(mc_vfs::DummyFile::new(
            FileUrl::parse("unknown://host/x", &registry()).expect("url"),
        )));
        assert!(!adapter.is_application(&dummy));
        assert!(adapter.trash_provider().is_some());
        assert!(adapter.is_left_mouse_button(1));
        assert!(adapter.is_right_mouse_button(3));
        assert!(adapter.is_middle_mouse_button(2));
        assert!(adapter.is_forward_mouse_button(7));
        assert!(!adapter.is_forward_mouse_button(5));
        assert!(adapter.is_back_mouse_button(6));
        assert!(!adapter.is_back_mouse_button(4));

        let mut unavailable =
            LinuxDesktopAdapter::from_kind(LinuxDesktopKind::Xfce, &MockProbe::default());
        assert!(!unavailable.is_available());
        let dir = TempDir::new("os-linux-unavailable").expect("temp dir");
        unavailable.init(&mut temp_registry(&dir), false).expect("init still registers");
    }
}
