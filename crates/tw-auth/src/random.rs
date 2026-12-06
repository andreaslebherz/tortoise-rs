/*!
 * @brief Random numbers for SRP6, with a deterministic source for tests and replays.
 */

use num_bigint::BigUint;

/** @brief Source of random bytes; the server uses the OS, tests use a seeded stream. */
pub trait RandomSource {
    /** @brief Fills the buffer with random bytes. */
    fn fill(&mut self, buf: &mut [u8]);
}

/** @brief Operating-system randomness (getrandom: Linux, Windows, macOS). */
#[derive(Default)]
pub struct OsRandom;

impl RandomSource for OsRandom {
    fn fill(&mut self, buf: &mut [u8]) {
        getrandom::fill(buf).expect("operating system random source failed");
    }
}

/** @brief Seeded splitmix64 stream: identical bytes for identical seeds. Not for real logins. */
pub struct SeededRandom(pub u64);

impl RandomSource for SeededRandom {
    fn fill(&mut self, buf: &mut [u8]) {
        for chunk in buf.chunks_mut(8) {
            self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^= z >> 31;
            chunk.copy_from_slice(&z.to_le_bytes()[..chunk.len()]);
        }
    }
}

/**
 * @brief `BigNumber::SetRand(bytes * 8)` (BN_rand with top=0, bottom=1): exactly `bytes` long, top bit set, odd.
 */
pub fn random_number(rng: &mut dyn RandomSource, bytes: usize) -> BigUint {
    let mut buf = vec![0u8; bytes];
    rng.fill(&mut buf);
    buf[0] |= 1;
    buf[bytes - 1] |= 0x80;
    BigUint::from_bytes_le(&buf)
}
