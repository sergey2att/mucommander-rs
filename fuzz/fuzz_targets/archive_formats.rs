#![no_main]

//! Чтение архивных форматов этапа 5.2 (`mc-archive`): произвольные байты
//! подаются как zip/tar/gzip/bzip2/xz; парсеры и декодеры не должны паниковать,
//! зависать или читать больше лимита (поток содержимого ограничен `take`).

use std::io::Read;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use libfuzzer_sys::fuzz_target;
use mc_archive::{
    Archive, CompressedFormat, OpenOptions, SingleCompressedArchive, TarArchive, ZipArchive,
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

    let (extension, archive_kind) = match selector % 5 {
        0 => ("zip", 0_u8),
        1 => ("tar", 1),
        2 => ("gz", 2),
        3 => ("bz2", 3),
        _ => ("xz", 4),
    };
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let path =
        std::env::temp_dir().join(format!("mc-fuzz-{}-{id}.{extension}", std::process::id()));
    if std::fs::write(&path, content).is_err() {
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
        _ => Box::new(SingleCompressedArchive::new(handle, CompressedFormat::Xz)),
    };
    if let Ok(mut iterator) = archive.entries() {
        let mut count = 0_usize;
        while count < 64 {
            let Ok(Some(entry)) = iterator.next_entry() else {
                break;
            };
            if let Ok(stream) = archive.open_entry(&entry) {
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
