//! Опрос версии ОС без JVM.
//!
//! Платформенные ветви изолированы здесь и компилируются под целевую ОС:
//! macOS — `sw_vers -productVersion` (та же продуктовая версия, что отдаёт
//! JVM в `os.version`) с запасным `uname -r`; Linux — `uname -r` (или
//! `/proc/sys/kernel/osrelease`); Windows — `cmd /C ver`. Тесты вызывают
//! разбор строк отдельно от этих вызовов.

#[cfg(all(unix, not(target_os = "linux")))]
fn uname_release() -> Option<String> {
    command_stdout("uname", &["-r"])
}

#[cfg(target_os = "macos")]
pub fn query_raw_version() -> Option<String> {
    command_stdout("sw_vers", &["-productVersion"]).map_or_else(uname_release, Some)
}

#[cfg(target_os = "linux")]
pub fn query_raw_version() -> Option<String> {
    match std::fs::read_to_string("/proc/sys/kernel/osrelease") {
        Ok(raw) if !raw.trim().is_empty() => Some(raw.trim().to_owned()),
        _ => command_stdout("uname", &["-r"]),
    }
}

#[cfg(windows)]
pub fn query_raw_version() -> Option<String> {
    // ponytail: `ver` вместо WinAPI — Windows вне v1 (открытый вопрос 7);
    // заменить на RtlGetVersion из mc-sys-win при портировании Windows.
    command_stdout("cmd", &["/C", "ver"])
}

#[cfg(all(unix, not(any(target_os = "macos", target_os = "linux"))))]
pub fn query_raw_version() -> Option<String> {
    uname_release()
}

#[cfg(not(any(unix, windows)))]
pub fn query_raw_version() -> Option<String> {
    None
}

fn command_stdout(program: &str, args: &[&str]) -> Option<String> {
    let output = std::process::Command::new(program).args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    let trimmed = text.trim();
    if trimmed.is_empty() { None } else { Some(trimmed.to_owned()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn command_stdout__successful_command__trimmed_stdout() {
        assert_eq!(command_stdout("echo", &["27.3"]).as_deref(), Some("27.3"));
    }

    #[cfg(unix)]
    #[test]
    fn command_stdout__failed_command__none() {
        assert_eq!(command_stdout("sh", &["-c", "exit 3"]), None);
    }

    #[test]
    fn command_stdout__missing_program__none() {
        assert_eq!(command_stdout("mc-runtime-no-such-program-xyz", &[]), None);
    }

    #[cfg(unix)]
    #[test]
    fn command_stdout__empty_output__none() {
        assert_eq!(command_stdout("sh", &["-c", "true"]), None);
    }

    #[cfg(unix)]
    #[test]
    fn command_stdout__non_utf8_output__none() {
        assert_eq!(command_stdout("sh", &["-c", "printf '\\377'"]), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn query_raw_version__macos__numeric_version() {
        let raw = query_raw_version().expect("macOS version query");
        assert_ne!(raw, "");
        assert!(raw.starts_with(|ch: char| ch.is_ascii_digit()), "unexpected: {raw}");
    }

    #[cfg(all(unix, not(target_os = "linux")))]
    #[test]
    fn uname_release__unix__non_empty() {
        let raw = uname_release().expect("uname query");
        assert_ne!(raw, "");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn query_raw_version__linux__numeric_version() {
        let raw = query_raw_version().expect("Linux version query");
        assert_ne!(raw, "");
        assert!(raw.starts_with(|ch: char| ch.is_ascii_digit()), "unexpected: {raw}");
    }
}
