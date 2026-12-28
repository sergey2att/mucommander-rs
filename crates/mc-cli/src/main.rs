//! Точка входа headless CLI `mc`.
#![forbid(unsafe_code)]

use std::ffi::OsString;
use std::io;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let stdout = io::stdout();
    let stderr = io::stderr();
    // `run` сбрасывает буфер сам и сообщает об ошибке записи.
    let mut out = io::BufWriter::new(stdout.lock());
    let mut err = stderr.lock();
    let code = mc_cli::run(&args, &mut out, &mut err);
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}
