/*!
 * @brief Trace digests, computed exactly as the C++ trace writer (`DeterministicTrace.cpp`) does, so a Rust
 * server's trace can be compared line by line with the oracle's (format: docs/trace-format.md).
 */

/** @brief FNV-1a offset basis. */
pub const FNV_BASIS: u64 = 0xcbf2_9ce4_8422_2325;

/** @brief FNV-1a over bytes, continuing from h. */
pub fn fnv1a(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/** @brief Position quantized to 1/1000 yard; non-finite values map to i32::MIN, as in C++. */
pub fn quantize(v: f32) -> i32 {
    if v.is_finite() {
        (f64::from(v) * 1000.0).round() as i32
    } else {
        i32::MIN
    }
}

/** @brief Entity digest: guid, type id, quantized x/y/z/orientation, then every update field. */
pub fn entity_hash(guid: u64, type_id: u8, pos: [f32; 4], fields: &[u32]) -> u64 {
    let mut h = fnv1a(FNV_BASIS, &guid.to_le_bytes());
    h = fnv1a(h, &[type_id]);
    for v in pos {
        h = fnv1a(h, &quantize(v).to_le_bytes());
    }
    for f in fields {
        h = fnv1a(h, &f.to_le_bytes());
    }
    h
}

/** @brief Map digest from (guid, entity hash) pairs; sorts by guid first, as the C++ std::map does. */
pub fn map_hash(entities: &mut [(u64, u64)]) -> u64 {
    entities.sort_unstable_by_key(|e| e.0);
    entities.iter().fold(FNV_BASIS, |h, (guid, hash)| {
        fnv1a(fnv1a(h, &guid.to_le_bytes()), &hash.to_le_bytes())
    })
}

/** @brief Packet digest of one session in one tick, fed in send order. */
#[derive(Clone, Copy, Debug)]
pub struct SessionDigest {
    pub count: u32,
    pub hash: u64,
}

impl Default for SessionDigest {
    /** @brief No packets yet. */
    fn default() -> Self {
        Self {
            count: 0,
            hash: FNV_BASIS,
        }
    }
}

impl SessionDigest {
    /** @brief Adds one sent packet: opcode (u16), size (u32), body. */
    pub fn add(&mut self, opcode: u16, body: &[u8]) {
        self.count += 1;
        self.hash = fnv1a(self.hash, &opcode.to_le_bytes());
        self.hash = fnv1a(self.hash, &(body.len() as u32).to_le_bytes());
        self.hash = fnv1a(self.hash, body);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /** @brief Published FNV-1a 64 test vectors. */
    fn fnv_vectors() {
        assert_eq!(fnv1a(FNV_BASIS, b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(FNV_BASIS, b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a(FNV_BASIS, b"foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    /** @brief Quantization rounds half away from zero like std::lround and maps NaN to i32::MIN. */
    fn quantization() {
        // 0.0625 * 1000 = 62.5 exactly: halves round away from zero
        assert_eq!(quantize(0.0625), 63);
        assert_eq!(quantize(-0.0625), -63);
        assert_eq!(quantize(f32::NAN), i32::MIN);
    }
}
