//! Property-проверки `mc-io` (`proptest`): контрольные суммы против наивных
//! реализаций, копирование/ограничение потоков и идемпотентность NFD.
#![forbid(unsafe_code)]
#![allow(non_snake_case)]
// R4: тестовый крейт — expect() допустим.
#![allow(clippy::expect_used)]

use mc_io::{
    Adler32, BoundedInputStream, ChecksumInputStream, Crc32, Digest, copy_stream,
    copy_stream_limited, normalize_with_nfd,
};
use proptest::prelude::*;
use std::io::{Cursor, Read};
use unicode_normalization::is_nfd;

fn naive_crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            if crc & 1 == 1 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

fn naive_adler32(data: &[u8]) -> u32 {
    let mut a = 1_u32;
    let mut b = 0_u32;
    for &byte in data {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

proptest! {
    #[test]
    fn crc32__arbitrary_bytes__matches_naive(data in proptest::collection::vec(any::<u8>(), 0..600)) {
        let mut crc = Crc32::new();
        crc.update(&data);
        prop_assert_eq!(crc.value(), naive_crc32(&data));

        let mut stream = ChecksumInputStream::new(Cursor::new(data), Crc32::new());
        let mut drained = Vec::new();
        stream.read_to_end(&mut drained).expect("read");
        prop_assert_eq!(stream.get_checksum_bytes(), naive_crc32(&drained).to_be_bytes().to_vec());
    }

    #[test]
    fn adler32__arbitrary_bytes__matches_naive(data in proptest::collection::vec(any::<u8>(), 0..6000)) {
        let mut adler = Adler32::new();
        adler.update(&data);
        prop_assert_eq!(adler.value(), naive_adler32(&data));
        let mut digest = adler;
        prop_assert_eq!(Digest::digest(&mut digest), naive_adler32(&data).to_be_bytes().to_vec());
    }

    #[test]
    fn copy_stream__arbitrary_data_and_buffer__copies_exactly(
        data in proptest::collection::vec(any::<u8>(), 0..500),
        buffer_size in 1usize..=64,
        limit in 0usize..=600,
    ) {
        let mut input = Cursor::new(data.clone());
        let mut output = Vec::new();
        let copied = copy_stream(&mut input, &mut output).expect("copy");
        prop_assert_eq!(copied, u64::try_from(data.len()).expect("fits"));
        prop_assert_eq!(output, data.as_slice());

        let mut input = Cursor::new(data.clone());
        let mut output = Vec::new();
        let copied = copy_stream_limited(&mut input, &mut output, buffer_size, u64::try_from(limit).expect("fits")).expect("copy");
        let expected = &data[..data.len().min(limit)];
        prop_assert_eq!(copied, u64::try_from(expected.len()).expect("fits"));
        prop_assert_eq!(output, expected);
    }

    #[test]
    fn bounded_input__arbitrary_stream__never_exceeds_limit(
        data in proptest::collection::vec(any::<u8>(), 0..300),
        allowed in 0usize..=320,
    ) {
        let allowed_u64 = u64::try_from(allowed).expect("fits");
        let mut stream = BoundedInputStream::new(Cursor::new(data.clone()), Some(allowed_u64), false);
        let mut output = Vec::new();
        stream.read_to_end(&mut output).expect("read");
        prop_assert_eq!(output.len(), allowed.min(data.len()));
        prop_assert_eq!(output.as_slice(), &data[..output.len()]);
        prop_assert_eq!(mc_io::Bounded::processed_bytes(&stream), allowed_u64.min(u64::try_from(data.len()).expect("fits")));
    }

    #[test]
    fn normalize_with_nfd__arbitrary_text__idempotent(input in ".*") {
        let once = normalize_with_nfd(&input);
        prop_assert!(is_nfd(&once));
        let twice = normalize_with_nfd(&once);
        prop_assert_eq!(once.as_ref(), twice.as_ref());
    }
}
