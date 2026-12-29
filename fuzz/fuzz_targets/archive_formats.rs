#![no_main]

//! Чтение архивных форматов этапов 5.2–5.5 (`mc-archive`): произвольные байты
//! подаются как zip/tar/gzip/bzip2/xz/iso/ar/cpio/rpm/lst/7z/rar; парсеры и декодеры
//! не должны паниковать, зависать или читать больше лимита (поток содержимого
//! ограничен `take`). Для lst содержимое записей не открывается, чтобы
//! произвольная строка базового каталога не читала файлы хоста.

use std::io::Read;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use libfuzzer_sys::fuzz_target;
use mc_archive::{
    ArArchive, Archive, CompressedFormat, CpioArchive, IsoArchive, LstArchive, OpenOptions,
    RarArchive, RpmArchive, SevenZipArchive, SingleCompressedArchive, TarArchive, ZipArchive,
    decode_entry_name, single_entry_path,
};
use mc_vfs::FileHandle;
use mc_vfs_local::LocalFile;

static COUNTER: AtomicU64 = AtomicU64::new(0);

fuzz_target!(|data: &[u8]| {
    let Some((&selector, content)) = data.split_first() else {
        return;
    };
    let _ = decode_entry_name(content, selector & 1 != 0);
    let name = String::from_utf8_lossy(content);
    let _ = single_entry_path(&name, Some("tar.gz"));
    let _ = OpenOptions::new().with_password("fuzz");

    let (extension, archive_kind) = match selector % 12 {
        0 => ("zip", 0_u8),
        1 => ("tar", 1),
        2 => ("gz", 2),
        3 => ("bz2", 3),
        4 => ("xz", 4),
        5 => ("iso", 5),
        6 => ("ar", 6),
        7 => ("cpio", 7),
        8 => ("rpm", 8),
        9 => ("lst", 9),
        10 => ("7z", 10),
        _ => ("rar", 11),
    };
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let path =
        std::env::temp_dir().join(format!("mc-fuzz-{}-{id}.{extension}", std::process::id()));
    let bytes = if archive_kind == 5 { iso_image(content) } else { content.to_vec() };
    if std::fs::write(&path, &bytes).is_err() {
        return;
    }
    let Some(location) = path.to_str() else {
        let _ = std::fs::remove_file(&path);
        return;
    };
    let Ok(local) = LocalFile::from_absolute_location(location) else {
        let _ = std::fs::remove_file(&path);
        return;
    };
    let handle = FileHandle::new(Arc::new(local));
    let archive: Box<dyn Archive> = match archive_kind {
        0 => Box::new(ZipArchive::new(handle, None)),
        1 => Box::new(TarArchive::new(handle)),
        2 => Box::new(SingleCompressedArchive::new(handle, CompressedFormat::Gzip)),
        3 => Box::new(SingleCompressedArchive::new(handle, CompressedFormat::Bzip2)),
        4 => Box::new(SingleCompressedArchive::new(handle, CompressedFormat::Xz)),
        5 => Box::new(IsoArchive::new(handle)),
        6 => Box::new(ArArchive::new(handle)),
        7 => Box::new(CpioArchive::new(handle)),
        8 => Box::new(RpmArchive::new(handle)),
        9 => Box::new(LstArchive::new(handle)),
        10 => Box::new(SevenZipArchive::new(handle, None)),
        _ => Box::new(RarArchive::new(handle, None)),
    };
    if let Ok(mut iterator) = archive.entries() {
        let mut count = 0_usize;
        while count < 64 {
            let Ok(Some(entry)) = iterator.next_entry() else {
                break;
            };
            if archive_kind != 9
                && let Ok(stream) = archive.open_entry(&entry)
            {
                let mut limited = stream.take(64 * 1024);
                let mut buffer = [0_u8; 4096];
                let _ = limited.read(&mut buffer);
            }
            count += 1;
        }
        let _ = iterator.close();
    }
    let _ = std::fs::remove_file(&path);
});

/// Синтетический ISO-образ: PVD в секторе 16 с корневым каталогом в секторе 18,
/// произвольные байты — данные каталога и содержимое записей.
fn iso_image(content: &[u8]) -> Vec<u8> {
    const SECTOR: usize = 2048;
    let mut image = vec![0_u8; 18 * SECTOR];
    image[16 * SECTOR] = 1;
    image[16 * SECTOR + 1..16 * SECTOR + 6].copy_from_slice(b"CD001");
    let root = 16 * SECTOR + 156;
    image[root] = 34;
    image[root + 2..root + 6].copy_from_slice(&18_u32.to_le_bytes());
    image[root + 10..root + 14].copy_from_slice(&(SECTOR as u32).to_le_bytes());
    image[root + 25] = 0x02;
    image[root + 32] = 1;
    image.extend_from_slice(content);
    image
}
