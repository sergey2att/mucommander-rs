//! Golden-фикстуры `mc-io`, снятые с Java-оригинала (`docs/fixtures/io/`).
//!
//! `checksums.tsv` — `ChecksumInputStream`/`CRC32MessageDigest`/
//! `Adler32MessageDigest`/`ByteUtils.toHexString`; `streams.tsv` — поведение
//! ограниченных, счётчиковых, множественных и копирующих потоков.
//! Эталон переснимается `scripts/gen-fixtures.sh`.
#![forbid(unsafe_code)]
#![allow(non_snake_case)]
// R4: тестовый крейт — expect() допустим.
#![allow(clippy::expect_used)]

use mc_io::{
    Adler32, BoundedInputStream, BoundedOutputStream, ByteCounter, ChecksumInputStream,
    ChecksumOutputStream, CounterInputStream, CounterOutputStream, Crc32, Digest,
    MultiOutputStream, RandomAccess, RandomAccessWrite, StreamOutOfBoundException, copy_stream,
    copy_stream_limited, copy_stream_with_buffer_size, read_up_to, skip_fully,
};
use mc_testkit::fixture_path;
use std::fs;
use std::io::{Cursor, Read, Write};
use std::sync::Arc;

fn read_tsv(relative: &str) -> Vec<Vec<String>> {
    let text = fs::read_to_string(fixture_path(relative)).expect("read fixture");
    text.lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .skip(1)
        .map(|line| line.split('\t').map(str::to_owned).collect())
        .collect()
}

fn decode_hex(field: &str) -> Vec<u8> {
    assert!(field.len() % 2 == 0, "odd hex length: {field}");
    let bytes = field.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let hi = hex_nibble(pair[0]);
        let lo = hex_nibble(pair[1]);
        out.push((hi << 4) | lo);
    }
    out
}

#[allow(clippy::missing_const_for_fn)]
fn hex_nibble(byte: u8) -> u8 {
    match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => byte - b'a' + 10,
        other => panic!("bad hex digit: {other}"),
    }
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0F)]));
    }
    out
}

fn hex_to_value(field: &str) -> u64 {
    field.parse().expect("decimal value")
}

struct MemoryFile {
    data: Vec<u8>,
    offset: u64,
}

impl MemoryFile {
    const fn new(data: Vec<u8>) -> Self {
        Self { data, offset: 0 }
    }
}

impl Read for MemoryFile {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let start = usize::try_from(self.offset).expect("offset fits").min(self.data.len());
        let n = (self.data.len() - start).min(buf.len());
        buf[..n].copy_from_slice(&self.data[start..start + n]);
        self.offset = u64::try_from(start + n).expect("offset fits");
        Ok(n)
    }
}

impl Write for MemoryFile {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let start = usize::try_from(self.offset).expect("offset fits");
        let end = start + buf.len();
        if self.data.len() < end {
            self.data.resize(end, 0);
        }
        self.data[start..end].copy_from_slice(buf);
        self.offset = u64::try_from(end).expect("offset fits");
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl RandomAccess for MemoryFile {
    fn get_offset(&mut self) -> std::io::Result<u64> {
        Ok(self.offset)
    }

    fn get_length(&mut self) -> std::io::Result<u64> {
        Ok(u64::try_from(self.data.len()).expect("length fits"))
    }

    fn seek(&mut self, offset: u64) -> std::io::Result<()> {
        self.offset = offset;
        Ok(())
    }
}

impl RandomAccessWrite for MemoryFile {
    fn set_length(&mut self, new_length: u64) -> std::io::Result<()> {
        self.data.resize(usize::try_from(new_length).expect("length fits"), 0);
        Ok(())
    }
}

#[test]
fn checksums__golden_fixture__crc32_and_adler32_match_java() {
    let rows = read_tsv("io/checksums.tsv");
    assert_eq!(rows.len(), 4);
    for row in rows {
        assert_eq!(row.len(), 8, "row: {row:?}");
        let case_id = &row[0];
        let input = decode_hex(&row[1]);

        let expected_crc_value = hex_to_value(&row[2]);
        let expected_crc_digest = decode_hex(&row[3]);
        let expected_adler_value = hex_to_value(&row[5]);
        let expected_adler_digest = decode_hex(&row[6]);

        let mut crc = Crc32::new();
        crc.update(&input);
        assert_eq!(
            u64::from(crc.value()),
            expected_crc_value,
            "crc32 value mismatch for {case_id}"
        );
        assert_eq!(crc.digest(), expected_crc_digest, "crc32 digest mismatch for {case_id}");

        let mut adler = Adler32::new();
        adler.update(&input);
        assert_eq!(
            u64::from(adler.value()),
            expected_adler_value,
            "adler32 value mismatch for {case_id}"
        );
        assert_eq!(adler.digest(), expected_adler_digest, "adler32 digest mismatch for {case_id}");

        let mut crc_in = ChecksumInputStream::new(Cursor::new(input.clone()), Crc32::new());
        let mut drain = Vec::new();
        crc_in.read_to_end(&mut drain).expect("read crc stream");
        assert_eq!(drain, input);
        assert_eq!(crc_in.get_checksum_string(), row[4], "crc32 string for {case_id}");

        let mut adler_in = ChecksumInputStream::new(Cursor::new(input.clone()), Adler32::new());
        drain.clear();
        adler_in.read_to_end(&mut drain).expect("read adler stream");
        assert_eq!(adler_in.get_checksum_string(), row[7], "adler32 string for {case_id}");

        let mut crc_out = ChecksumOutputStream::new(Vec::new(), Crc32::new());
        crc_out.write_all(&input).expect("write crc stream");
        crc_out.flush().expect("flush");
        assert_eq!(crc_out.get_checksum_bytes(), expected_crc_digest);

        let mut adler_out = ChecksumOutputStream::new(Vec::new(), Adler32::new());
        adler_out.write_all(&input).expect("write adler stream");
        adler_out.flush().expect("flush");
        assert_eq!(adler_out.get_checksum_bytes(), expected_adler_digest);
    }
}

#[test]
fn streams__golden_fixture__matches_java() {
    let rows = read_tsv("io/streams.tsv");
    assert_eq!(rows.len(), 13);
    for row in rows {
        assert_eq!(row.len(), 5, "row: {row:?}");
        let case_id = row[0].as_str();
        let input = if row[2] == "-" { Vec::new() } else { decode_hex(&row[2]) };
        let expected_result = row[3].as_str();
        let expected_value = row[4].as_str();

        match case_id {
            "copy_stream" => {
                let mut output = Vec::new();
                let copied =
                    copy_stream(&mut Cursor::new(input), &mut output).expect("copy_stream");
                assert_eq!(encode_hex(&output), expected_result);
                assert_eq!(copied.to_string(), expected_value);
            }
            "copy_stream_buffer3" => {
                let mut output = Vec::new();
                let copied = copy_stream_with_buffer_size(&mut Cursor::new(input), &mut output, 3)
                    .expect("copy_stream buffered");
                assert_eq!(encode_hex(&output), expected_result);
                assert_eq!(copied.to_string(), expected_value);
            }
            "copy_stream_limited5" => {
                let mut output = Vec::new();
                let copied = copy_stream_limited(&mut Cursor::new(input), &mut output, 64, 5)
                    .expect("copy_stream limited");
                assert_eq!(encode_hex(&output), expected_result);
                assert_eq!(copied.to_string(), expected_value);
            }
            "skip_fully_then_copy" => {
                let mut input = Cursor::new(input);
                skip_fully(&mut input, 4).expect("skip_fully");
                let mut output = Vec::new();
                let copied = copy_stream(&mut input, &mut output).expect("copy");
                assert_eq!(encode_hex(&output), expected_result);
                assert_eq!(copied.to_string(), expected_value);
            }
            "read_up_to_8_of_5" => {
                let mut buffer = [0_u8; 8];
                let read = read_up_to(&mut Cursor::new(input), &mut buffer).expect("read_up_to");
                assert_eq!(encode_hex(&buffer[..read]), expected_result);
                assert_eq!(read.to_string(), expected_value);
            }
            "bounded_input_truncate" => {
                let mut bounded = BoundedInputStream::new(Cursor::new(input), Some(4), false);
                let mut output = Vec::new();
                let copied = copy_stream(&mut bounded, &mut output).expect("copy bounded");
                assert_eq!(output.len(), usize::try_from(copied).expect("fits"));
                assert_eq!(encode_hex(&output), expected_result);
                assert_eq!(expected_value, "4");
                assert_eq!(mc_io::Bounded::processed_bytes(&bounded), 4);
            }
            "bounded_input_overflow" => {
                let mut bounded = BoundedInputStream::new(Cursor::new(input), Some(4), true);
                let mut buffer = [0_u8; 4];
                bounded.read_exact(&mut buffer).expect("read 4 allowed bytes");
                let error = bounded.read(&mut [0_u8; 1]).expect_err("must fail past limit");
                assert!(
                    error
                        .get_ref()
                        .and_then(|e| e.downcast_ref::<StreamOutOfBoundException>())
                        .is_some()
                );
                assert_eq!(expected_value, "out_of_bound:4");
                assert_eq!(mc_io::Bounded::processed_bytes(&bounded), 4);
            }
            "bounded_output_truncate" => {
                let mut output = Vec::new();
                {
                    let mut bounded = BoundedOutputStream::new(&mut output, Some(4));
                    assert_eq!(bounded.write(&input).expect("write bounded"), 4);
                    assert_eq!(
                        mc_io::Bounded::processed_bytes(&bounded).to_string(),
                        expected_value
                    );
                }
                assert_eq!(encode_hex(&output), expected_result);
            }
            "counter_input" => {
                let mut counter_in = CounterInputStream::new(Cursor::new(input));
                let mut first = [0_u8; 3];
                counter_in.read_exact(&mut first).expect("read first bytes");
                assert_eq!(counter_in.skip(2).expect("skip counted"), 2);
                counter_in.set_count_skipped_bytes(false);
                assert_eq!(counter_in.skip(1).expect("skip uncounted"), 1);
                let mut rest = Vec::new();
                copy_stream(&mut counter_in, &mut rest).expect("copy rest");
                assert_eq!(encode_hex(&rest), expected_result);
                assert_eq!(counter_in.counter().get_byte_count().to_string(), expected_value);
            }
            "counter_output" => {
                let mut counter_out = CounterOutputStream::new(Vec::new());
                counter_out.write_all(&input).expect("write");
                counter_out.flush().expect("flush");
                assert_eq!(counter_out.counter().get_byte_count().to_string(), expected_value);
                let (inner, _) = counter_out.into_parts();
                assert_eq!(encode_hex(&inner), expected_result);
            }
            "multi_output" => {
                let mut multi = MultiOutputStream::new();
                multi.add_output_stream(Vec::new());
                multi.add_output_stream(Vec::new());
                multi.write_all(&input).expect("write multi");
                multi.flush().expect("flush multi");
                let streams = multi.into_streams();
                let rendered = format!("{}:{}", encode_hex(&streams[0]), encode_hex(&streams[1]));
                assert_eq!(rendered, expected_result);
                assert_eq!(streams.len().to_string(), expected_value);
            }
            "copy_chunk" => {
                let mut source = MemoryFile::new(input);
                let mut destination = MemoryFile::new(vec![0_u8; 16]);
                mc_io::copy_chunk(&mut source, &mut destination, 2, 3, 5).expect("copy chunk");
                assert_eq!(encode_hex(&destination.data), expected_result);
                assert_eq!(expected_value, "5");
            }
            "byte_counter_added" => {
                let current = Arc::new(ByteCounter::new());
                let total = ByteCounter::with_added(Arc::clone(&current));
                current.add(3);
                total.add(2);
                let first = total.get_byte_count();
                current.reset();
                let second = total.get_byte_count();
                assert_eq!(format!("{first}:{second}"), expected_value);
            }
            other => panic!("unexpected fixture case: {other}"),
        }
    }
}
