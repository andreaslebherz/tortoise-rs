/*!
 * @brief Helpers that give `BigUint` the byte semantics of the C++ `BigNumber` (OpenSSL BN).
 */

use num_bigint::BigUint;

/** @brief `BigNumber::SetBinary`: little-endian bytes to a number. */
pub fn from_le(bytes: &[u8]) -> BigUint {
    BigUint::from_bytes_le(bytes)
}

/** @brief `BigNumber::AsByteArray()`: little-endian, minimal length, empty for zero. */
pub fn to_le_min(n: &BigUint) -> Vec<u8> {
    if n.bits() == 0 {
        return Vec::new();
    }
    n.to_bytes_le()
}

/** @brief `BigNumber::AsByteArray(size)`: little-endian, zero-padded up to `size` bytes (never truncated). */
pub fn to_le_padded(n: &BigUint, size: usize) -> Vec<u8> {
    let mut bytes = to_le_min(n);
    if bytes.len() < size {
        bytes.resize(size, 0);
    }
    bytes
}

/** @brief `BigNumber::SetHexStr`: big-endian hex, either case. Invalid text gives zero, as BN_hex2bn does. */
pub fn from_hex(hex: &str) -> BigUint {
    BigUint::parse_bytes(hex.as_bytes(), 16).unwrap_or_default()
}

/** @brief `BigNumber::AsHexStr` (BN_bn2hex): uppercase, two digits per byte, "0" for zero. */
pub fn to_hex(n: &BigUint) -> String {
    if n.bits() == 0 {
        return "0".to_owned();
    }
    n.to_bytes_be().iter().map(|b| format!("{b:02X}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /** @brief Leading-zero bytes are dropped by minimal forms and restored by padding, as in OpenSSL. */
    fn byte_conventions() {
        let n = from_le(&[0x01, 0x02, 0x00]);
        assert_eq!(to_le_min(&n), vec![0x01, 0x02]);
        assert_eq!(to_le_padded(&n, 4), vec![0x01, 0x02, 0x00, 0x00]);
        assert_eq!(to_hex(&n), "0201");
        assert_eq!(to_hex(&from_hex("00abc")), "0ABC");
        assert_eq!(to_le_min(&BigUint::default()), Vec::<u8>::new());
        assert_eq!(to_hex(&BigUint::default()), "0");
    }
}
