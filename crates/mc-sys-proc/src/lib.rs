//! Платформенные вызовы ОС для метрик текущего процесса.
//!
//! Единственная функция — пиковое потребление памяти (`ru_maxrss`). Это
//! единственное место с `unsafe` в workspace (R4: `unsafe` допустим только
//! в `mc-sys-*`, с `// SAFETY:`-обоснованием и тестом).
#![deny(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

use std::mem::MaybeUninit;

/// Возвращает пиковое потребление резидентной памяти текущим процессом в байтах.
///
/// На macOS `ru_maxrss` измеряется в байтах, на Linux — в килобайтах; функция
/// приводит обе платформы к байтам. При ошибке системного вызова возвращает `0`.
#[must_use]
#[allow(unsafe_code)]
pub fn max_rss_bytes() -> u64 {
    let mut usage = MaybeUninit::<libc::rusage>::uninit();
    // SAFETY: `getrusage(RUSAGE_SELF)` пишет инициализированную структуру `rusage`
    // в переданный указатель; указатель валиден и указывает на `MaybeUninit<rusage>`.
    let status = unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) };
    if status != 0 {
        return 0;
    }
    // SAFETY: системный вызов вернул 0, значит структура полностью инициализирована.
    let raw = unsafe { usage.assume_init() }.ru_maxrss;
    let value = u64::try_from(raw.max(0)).unwrap_or(0);
    // macOS отдаёт ru_maxrss в байтах, Linux — в килобайтах.
    #[cfg(target_os = "macos")]
    {
        value
    }
    #[cfg(not(target_os = "macos"))]
    {
        value * 1024
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn max_rss_bytes__after_touching_pages__counts_allocated_memory_in_bytes() {
        const CHUNK: usize = 8 * 1024 * 1024;
        let before = max_rss_bytes();
        assert!(before > 0, "getrusage should report a positive RSS");
        let mut buffer = vec![0u8; CHUNK];
        for byte in buffer.iter_mut().step_by(4096) {
            *byte = 1;
        }
        std::hint::black_box(&buffer);
        let after = max_rss_bytes();
        drop(buffer);
        assert!(after >= before);
        assert!(after >= CHUNK as u64, "peak RSS {after} should include 8 MiB buffer");
    }
}
