//! Интеграционные тесты `mc-io`: совместная работа потоков на реальных
//! файлах и в многопоточном сценарии.
#![forbid(unsafe_code)]
#![allow(non_snake_case)]
// R4: тестовый крейт — expect() допустим.
#![allow(clippy::expect_used)]

use mc_io::base64::STANDARD_TABLE;
use mc_io::{
    Base64InputStream, Base64OutputStream, BomReader, BomWriter, BoundedInputStream, ByteCounter,
    ChecksumOutputStream, CounterInputStream, CounterOutputStream, Crc32, MultiOutputStream,
    ThroughputLimitInputStream, UTF8_BOM, copy_stream, to_hex_string,
};
use mc_testkit::{TempDir, deterministic_bytes};
use std::fs::{self, File};
use std::io::{Cursor, Read, Write};
use std::sync::Arc;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

#[test]
fn file_pipeline__counter_throughput_checksum_copy__matches_source() {
    let dir = TempDir::new("io-pipeline").expect("temp dir");
    let source_path = dir.path().join("source.bin");
    let target_path = dir.path().join("target.bin");
    let data = deterministic_bytes(42, 100_000);
    fs::write(&source_path, &data).expect("write source");

    let mut expected_crc = Crc32::new();
    expected_crc.update(&data);
    let expected_crc_hex = to_hex_string(&expected_crc.value().to_be_bytes());

    let source_counter = Arc::new(ByteCounter::new());
    let source = File::open(&source_path).expect("open source");
    let mut reader = CounterInputStream::with_counter(
        ThroughputLimitInputStream::with_limit(source, Some(10_000_000)),
        Arc::clone(&source_counter),
    );
    let target = File::create(&target_path).expect("create target");
    let mut writer = ChecksumOutputStream::new(CounterOutputStream::new(target), Crc32::new());

    let copied = copy_stream(&mut reader, &mut writer).expect("copy pipeline");
    writer.flush().expect("flush target");
    let checksum_hex = writer.get_checksum_string();
    let target_counter = writer.into_inner();
    let written = target_counter.counter().get_byte_count();
    let (target_file, _) = target_counter.into_parts();
    drop(target_file);

    assert_eq!(copied, data.len() as u64);
    assert_eq!(source_counter.get_byte_count(), data.len() as u64);
    assert_eq!(written, data.len() as u64);
    assert_eq!(checksum_hex, expected_crc_hex);
    assert_eq!(fs::read(&target_path).expect("read target"), data);

    let source = File::open(&source_path).expect("reopen source");
    let mut bounded = BoundedInputStream::new(source, Some(4096), false);
    let mut head = Vec::new();
    let head_copied = copy_stream(&mut bounded, &mut head).expect("bounded copy");
    assert_eq!(head_copied, 4096);
    assert_eq!(head, data[..4096]);
}

#[test]
fn encoding_pipeline__bom_and_base64_streams__roundtrip_text() {
    let text = "Привет, muCommander! \u{1F600}";
    let mut bom_writer = BomWriter::new(Vec::new(), &UTF8_BOM);
    bom_writer.write_str(text).expect("write bom text");
    bom_writer.flush().expect("flush bom writer");
    let bom_bytes = bom_writer.into_inner();
    assert!(bom_bytes.starts_with(UTF8_BOM.signature()));

    let mut multi = MultiOutputStream::new();
    multi.add_output_stream(Vec::new());
    multi.add_output_stream(Vec::new());
    let mut b64_encoder = Base64OutputStream::new(multi, true, &STANDARD_TABLE);
    b64_encoder.write_all(&bom_bytes).expect("encode bom bytes");
    let mut multi = b64_encoder.finish().expect("finish base64");
    multi.flush().expect("flush multi");
    let streams = multi.into_streams();
    assert_eq!(streams.len(), 2);
    assert_eq!(streams[0], streams[1]);
    let encoded = streams[0].clone();

    let limited = ThroughputLimitInputStream::with_limit(Cursor::new(encoded), Some(1_000_000));
    let mut b64_decoder = Base64InputStream::new(limited, &STANDARD_TABLE);
    let mut restored = Vec::new();
    b64_decoder.read_to_end(&mut restored).expect("decode base64");
    assert_eq!(restored, bom_bytes);

    let mut reader = BomReader::new(Cursor::new(restored)).expect("bom reader");
    assert_eq!(reader.read_to_string().expect("read text"), text);
}

#[test]
fn throughput__zero_limit_in_reader_thread__blocks_until_set_limit() {
    let data = deterministic_bytes(9, 2048);
    let mut stream = ThroughputLimitInputStream::with_limit(Cursor::new(data.clone()), Some(0));
    let limiter = stream.limiter();
    let (result_tx, result_rx) = mpsc::channel();
    let handle = thread::spawn(move || {
        let mut out = Vec::new();
        let result = stream.read_to_end(&mut out).map(|_| out);
        result_tx.send(result).expect("send read result");
    });

    assert!(
        result_rx.recv_timeout(Duration::from_millis(50)).is_err(),
        "read must block while throughput limit is zero"
    );
    limiter.set_limit(Some(10_000_000));
    let out = result_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("read must finish after limit is raised")
        .expect("read succeeds");
    assert_eq!(out, data);
    handle.join().expect("join reader thread");
}
