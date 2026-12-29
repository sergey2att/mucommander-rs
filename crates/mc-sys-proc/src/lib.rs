//! Платформенные вызовы ОС для метрик текущего процесса и локального времени.
//!
//! Функции: пиковое потребление памяти (`ru_maxrss`) и смещение локальной
//! зоны относительно UTC (`localtime_r`). Это единственное место с `unsafe` в
//! workspace (R4: `unsafe` допустим только в `mc-sys-*`, с `// SAFETY:`-
//! обоснованием и тестом).
#![deny(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

use std::mem::MaybeUninit;

/// Возвращает смещение локальной зоны от UTC в секундах для `epoch_seconds`.
///
/// Положительное значение — восточнее UTC. Учитывает переход на летнее время,
/// как `TimeZone.getDefault().getOffset(millis)` в Java. При ошибке системного
/// вызова или на не-Unix платформах возвращает `0` (UTC), как безопасный
/// fallback.
#[must_use]
#[cfg(unix)]
#[allow(unsafe_code)]
#[allow(clippy::cast_possible_truncation)]
pub fn local_utc_offset_seconds(epoch_seconds: i64) -> i32 {
    let time = epoch_seconds as libc::time_t;
    let mut local = MaybeUninit::<libc::tm>::uninit();
    // SAFETY: `time` — валидный указатель на `time_t`; `localtime_r` пишет
    // структуру `tm` по переданному указателю и не удерживает его после
    // возврата. Нулевой указатель возвращается только при ошибке.
    let result = unsafe { libc::localtime_r(&raw const time, local.as_mut_ptr()) };
    if result.is_null() {
        return 0;
    }
    // SAFETY: `localtime_r` вернул ненулевой указатель, значит структура
    // `tm` полностью инициализирована.
    let offset = unsafe { local.assume_init() }.tm_gmtoff;
    i32::try_from(offset).unwrap_or(0)
}

/// Возвращает смещение локальной зоны от UTC в секундах для `epoch_seconds`.
///
/// На не-Unix платформах локальная зона не запрашивается: возвращается `0`
/// (UTC).
#[must_use]
#[cfg(not(unix))]
#[allow(clippy::missing_const_for_fn)]
pub fn local_utc_offset_seconds(_epoch_seconds: i64) -> i32 {
    0
}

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
    fn local_utc_offset_seconds__known_epochs__stay_within_a_day() {
        for epoch in [0_i64, -1, 1_700_000_000, 1_719_792_000] {
            let offset = local_utc_offset_seconds(epoch);
            assert!((-86_400..=86_400).contains(&offset), "offset {offset} for {epoch}");
            assert_eq!(offset % 60, 0, "offset {offset} must be whole minutes");
        }
    }

    #[test]
    fn local_utc_offset_seconds__out_of_range_and_dst_change__never_panics() {
        for epoch in [i64::MIN, i64::MAX, 1_700_000_000, 1_714_000_000] {
            let offset = local_utc_offset_seconds(epoch);
            assert!((-86_400..=86_400).contains(&offset));
        }
    }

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
