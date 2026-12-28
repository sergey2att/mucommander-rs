//! Вывод команд: строки результата и замеры `--stats`.

use std::fmt;
use std::io::Write;
use std::time::Duration;

/// Пишет строку результата.
pub fn line(out: &mut dyn Write, text: impl fmt::Display) -> Result<(), String> {
    writeln!(out, "{text}").map_err(|error| format!("cannot write output: {error}"))
}

/// Пишет предупреждение или ошибку; сбой самого `stderr` игнорируется — о нём
/// некому сообщить.
pub fn warn(err: &mut dyn Write, text: impl fmt::Display) {
    let _ = writeln!(err, "{text}");
}

/// Замеры `--stats` строками `key=value`; их читает `scripts/perf-gate.sh`.
pub fn stats(out: &mut dyn Write, operation: &str, elapsed: Duration) -> Result<(), String> {
    let peak_rss_kib = mc_sys_proc::max_rss_bytes() / 1024;
    line(out, format_args!("operation={operation}"))?;
    line(out, format_args!("elapsed_ms={:.3}", elapsed.as_secs_f64() * 1000.0))?;
    line(out, format_args!("peak_rss_kib={peak_rss_kib}"))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io;

    pub struct FailingWriter;

    impl Write for FailingWriter {
        fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("write failed"))
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::other("flush failed"))
        }
    }

    #[test]
    fn line__writer__appends_newline_or_reports_failure() {
        let mut out = Vec::new();
        line(&mut out, 7).expect("write");
        assert_eq!(out, b"7\n");
        assert_eq!(
            line(&mut FailingWriter, 7).expect_err("fail"),
            "cannot write output: write failed"
        );
    }

    #[test]
    fn warn__writer__appends_newline_and_ignores_failure() {
        let mut err = Vec::new();
        warn(&mut err, "careful");
        assert_eq!(err, b"careful\n");
        warn(&mut FailingWriter, "careful");
        assert!(FailingWriter.flush().is_err());
    }

    #[test]
    fn stats__operation__prints_three_keys() {
        let mut out = Vec::new();
        stats(&mut out, "copy", Duration::from_micros(1500)).expect("stats");
        let text = String::from_utf8(out).expect("utf-8");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[..2], ["operation=copy", "elapsed_ms=1.500"]);
        let peak = lines[2].strip_prefix("peak_rss_kib=").expect("key");
        assert!(peak.parse::<u64>().expect("number") > 0);
        assert!(stats(&mut FailingWriter, "copy", Duration::ZERO).is_err());
    }
}
