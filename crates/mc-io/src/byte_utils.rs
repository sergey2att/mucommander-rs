//! Утилиты для работы с битами и байтами (`ByteUtils`).
//!
//! `toHexString` в Java-оригинале отдаёт шестнадцатеричные цифры в нижнем
//! регистре; эта же функция используется потоками контрольных сумм
//! [`crate::checksum`].

/// Устанавливает или сбрасывает биты маски `bit` в значении `value`
/// (`ByteUtils.setBit`).
///
/// `bit` может содержать несколько бит: при `enabled == true` они
/// добавляются к `value` (`value | bit`), иначе сбрасываются
/// (`value & !bit`).
#[must_use]
pub const fn set_bit(value: i32, bit: i32, enabled: bool) -> i32 {
    if enabled { value | bit } else { value & !bit }
}

/// Возвращает шестнадцатеричное представление байтов в нижнем регистре
/// (`ByteUtils.toHexString`).
///
/// Каждый байт кодируется двумя цифрами; пустой срез даёт пустую строку.
#[must_use]
pub fn to_hex_string(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0F)]));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_bit__enabled__sets_bits() {
        assert_eq!(set_bit(0, 0o400, true), 0o400);
        assert_eq!(set_bit(0o001, 0o004, true), 0o005);
    }

    #[test]
    fn set_bit__disabled__clears_bits() {
        assert_eq!(set_bit(0o777, 0o400, false), 0o377);
        assert_eq!(set_bit(0o007, 0o002, false), 0o005);
    }

    #[test]
    fn set_bit__multiple_bits_mask__sets_or_clears_all() {
        assert_eq!(set_bit(0, 0o605, true), 0o605);
        assert_eq!(set_bit(0o777, 0o605, false), 0o172);
    }

    #[test]
    fn to_hex_string__bytes__lowercase_and_zero_padded() {
        assert_eq!(to_hex_string(&[0x6D, 0x75, 0x63, 0x6F, 0x0A]), "6d75636f0a");
        assert_eq!(to_hex_string(&[0x00, 0x0F, 0xFF]), "000fff");
    }

    #[test]
    fn to_hex_string__empty__returns_empty() {
        assert_eq!(to_hex_string(&[]), "");
    }
}
