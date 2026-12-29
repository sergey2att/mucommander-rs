//! Property-based проверки charset-слоя `mc-encoding` (R3).
#![allow(non_snake_case)]

use mc_encoding::{Charset, available_charsets, decode, encode, transcode};

use proptest::prelude::*;

proptest! {
    #[test]
    fn charset__arbitrary_text__encode_decode_never_panics(
        text in any::<String>(),
        encoding_index in 0..64_usize,
    ) {
        let names = available_charsets();
        let name = names[encoding_index % names.len()];
        let charset = Charset::for_name(name).expect("available charset");
        let encoded = charset.encode(&text);
        let _ = charset.decode(&encoded);
        let _ = charset.encode_strict(&text);
    }

    #[test]
    fn charset__arbitrary_bytes__decode_never_panics(
        bytes in prop::collection::vec(any::<u8>(), 0..128),
        encoding_index in 0..64_usize,
    ) {
        let names = available_charsets();
        let name = names[encoding_index % names.len()];
        let _ = decode(&bytes, name).expect("known charset");
        let _ = transcode(&bytes, name, "UTF-8").expect("known charsets");
    }

    #[test]
    fn charset__arbitrary_name__for_name_never_panics(name in any::<String>()) {
        let _ = Charset::for_name(&name);
        let _ = Charset::is_supported(&name);
        let _ = encode("text", &name);
    }
}
