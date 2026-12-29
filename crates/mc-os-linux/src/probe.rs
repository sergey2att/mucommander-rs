//! Опрос окружения ОС для определения рабочего стола и чтения настроек
//! GNOME/KDE (`System.getenv`, `ProcessRunner`, `gsettings`/`gconftool`/
//! `kreadconfig`).
//!
//! Абстракция [`SystemProbe`] позволяет тестировать адаптеры без реального
//! окружения и запуска процессов.

use std::env;
use std::path::Path;
use std::process::Command;

/// Источник переменных окружения, проверки команд в `PATH` и вывода команд
/// настроек рабочего стола.
pub trait SystemProbe: Send + Sync {
    /// Значение переменной окружения (`System.getenv`).
    fn env(&self, name: &str) -> Option<String>;

    /// Есть ли исполняемая программа `command` в `PATH` (в Java адаптеры
    /// проверяют это запуском команды; см. расхождения в бэклоге #79).
    fn command_exists(&self, command: &str) -> bool;

    /// Запускает команду и возвращает её stdout (пустая строка, если команда
    /// отработала без вывода), `None`, если запуск не удался.
    fn command_output(&self, command: &str, args: &[&str]) -> Option<String>;
}

/// Реальный опрос окружения процесса (`System.getenv` + `PATH` +
/// `std::process::Command`).
#[derive(Debug, Default, Clone, Copy)]
pub struct OsProbe;

impl SystemProbe for OsProbe {
    fn env(&self, name: &str) -> Option<String> {
        env::var(name).ok()
    }

    fn command_exists(&self, command: &str) -> bool {
        let path = Path::new(command);
        if command.contains('/') {
            return is_executable(path);
        }
        let Some(path_var) = env::var_os("PATH") else {
            return false;
        };
        env::split_paths(&path_var).any(|dir| is_executable(&dir.join(command)))
    }

    fn command_output(&self, command: &str, args: &[&str]) -> Option<String> {
        let mut process = Command::new(command);
        for arg in args {
            process.arg(arg);
        }
        let output = process.output().ok()?;
        Some(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

/// Проверяет, что путь — обычный файл с правом на исполнение.
fn is_executable(path: &Path) -> bool {
    path.is_file() && mc_sys_fs::access(path).execute
}

#[cfg(test)]
mod tests {
    use std::fs;

    use mc_testkit::TempDir;

    use super::*;

    #[test]
    fn os_probe__env__reads_variables() {
        let probe = OsProbe;
        assert_eq!(probe.env("PATH"), env::var("PATH").ok());
        assert!(probe.env("MC_OS_LINUX_DEFINITELY_MISSING_VAR").is_none());
    }

    #[test]
    fn os_probe__command_exists__checks_path_and_direct_paths() {
        let probe = OsProbe;
        let exe = env::current_exe().expect("current exe");
        assert!(probe.command_exists(&exe.to_string_lossy()));
        assert!(!probe.command_exists("/definitely/missing/binary"));
        assert!(!probe.command_exists("mc-definitely-missing-binary-xyz"));

        let dir = TempDir::new("os-linux-probe").expect("temp dir");
        let tool = dir.path().join("mc-fake-tool");
        fs::write(&tool, b"#!/bin/sh\nexit 0\n").expect("write tool");
        assert!(!probe.command_exists(&tool.to_string_lossy()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).expect("chmod");
            assert!(probe.command_exists(&tool.to_string_lossy()));
            // Ветка поиска по PATH: `sh` есть в системе.
            assert!(probe.command_exists("sh"));
        }
    }

    #[test]
    fn os_probe__command_output__captures_stdout_and_reports_spawn_errors() {
        let probe = OsProbe;
        #[cfg(unix)]
        {
            let output = probe.command_output("sh", &["-c", "printf 'hello'"]).expect("sh output");
            assert_eq!(output, "hello");
        }
        assert!(probe.command_output("/definitely/missing/binary", &[]).is_none());
    }

    #[test]
    fn is_executable__file_without_exec_bit_or_directory__false() {
        let dir = TempDir::new("os-linux-exec").expect("temp dir");
        let file = dir.path().join("file");
        fs::write(&file, b"x").expect("write");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).expect("chmod");
            assert!(!is_executable(&file));
            assert!(!is_executable(dir.path()));
            fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).expect("chmod");
            assert!(is_executable(&file));
        }
        #[cfg(not(unix))]
        {
            // На не-Unix `access` ориентируется на атрибут read-only; просто
            // проверяем, что функция не паникует.
            let _ = is_executable(&file);
        }
        assert!(!is_executable(&dir.path().join("missing")));
    }
}
