/*!
 * @brief The C++ server's random numbers: Mersenne Twister (`MTRand`, MT19937) and the `urand`/`irand`/
 * `frand`/`rand_norm` helpers of `Util.cpp`. Compat mode draws the same numbers in the same order.
 */

/** @brief State length. */
const N: usize = 624;
/** @brief Period parameter. */
const M: usize = 397;

/** @brief The Mersenne Twister exactly as the server's `MTRand` implements it (not quite MT19937, see `twist`). */
pub struct MtRand {
    state: [u32; N],
    next: usize,
    left: usize,
}

impl MtRand {
    /** @brief `MTRand::seed(uint32* bigSeed, len)`: seeded from an array of words. */
    pub fn from_array(key: &[u32]) -> Self {
        let mut r = Self {
            state: [0; N],
            next: 0,
            left: 0,
        };
        r.initialize(19_650_218);
        let (mut i, mut j) = (1usize, 0usize);
        let mut k = N.max(key.len());
        while k > 0 {
            let prev = r.state[i - 1];
            r.state[i] = (r.state[i] ^ (prev ^ (prev >> 30)).wrapping_mul(1_664_525))
                .wrapping_add(key[j])
                .wrapping_add(j as u32);
            i += 1;
            j += 1;
            if i >= N {
                r.state[0] = r.state[N - 1];
                i = 1;
            }
            if j >= key.len() {
                j = 0;
            }
            k -= 1;
        }
        k = N - 1;
        while k > 0 {
            let prev = r.state[i - 1];
            r.state[i] = (r.state[i] ^ (prev ^ (prev >> 30)).wrapping_mul(1_566_083_941))
                .wrapping_sub(i as u32);
            i += 1;
            if i >= N {
                r.state[0] = r.state[N - 1];
                i = 1;
            }
            k -= 1;
        }
        r.state[0] = 0x8000_0000;
        r.reload();
        r
    }

    /** @brief `MTRand::seed(uint32)`. */
    pub fn from_seed(seed: u32) -> Self {
        let mut r = Self {
            state: [0; N],
            next: 0,
            left: 0,
        };
        r.initialize(seed);
        r.reload();
        r
    }

    /** @brief The server's `SeedThreadRandom(uint64)`: the two halves as a two-word key. */
    pub fn from_u64(seed: u64) -> Self {
        Self::from_array(&[seed as u32, (seed >> 32) as u32])
    }

    /** @brief Knuth initialisation of the state. */
    fn initialize(&mut self, seed: u32) {
        self.state[0] = seed;
        for i in 1..N {
            let p = self.state[i - 1];
            self.state[i] = 1_812_433_253u32
                .wrapping_mul(p ^ (p >> 30))
                .wrapping_add(i as u32);
        }
    }

    /**
     * @brief One state word from the twist, with the vMaNGOS quirk: `uint32(-(int32)(loBit(s1) & 0x9908b0df))`
     * negates before masking, so odd words XOR with all ones instead of the MT19937 constant. Kept on
     * purpose: compat mode must draw exactly the C++ numbers.
     */
    fn twist(m: u32, s0: u32, s1: u32) -> u32 {
        m ^ (((s0 & 0x8000_0000) | (s1 & 0x7fff_ffff)) >> 1) ^ (s1 & 1).wrapping_neg()
    }

    /** @brief Generates the next N state words. */
    fn reload(&mut self) {
        let s = &mut self.state;
        for p in 0..N - M {
            s[p] = Self::twist(s[p + M], s[p], s[p + 1]);
        }
        for p in N - M..N - 1 {
            s[p] = Self::twist(s[p + M - N], s[p], s[p + 1]);
        }
        s[N - 1] = Self::twist(s[M - 1], s[N - 1], s[0]);
        self.left = N;
        self.next = 0;
    }

    /** @brief `randInt()`: a full 32-bit word. */
    pub fn next_u32(&mut self) -> u32 {
        if self.left == 0 {
            self.reload();
        }
        self.left -= 1;
        let mut s1 = self.state[self.next];
        self.next += 1;
        s1 ^= s1 >> 11;
        s1 ^= (s1 << 7) & 0x9d2c_5680;
        s1 ^= (s1 << 15) & 0xefc6_0000;
        s1 ^ (s1 >> 18)
    }

    /** @brief `randInt(n)`: uniform in [0, n] by masked rejection. */
    pub fn int_to(&mut self, n: u32) -> u32 {
        let mut used = n;
        used |= used >> 1;
        used |= used >> 2;
        used |= used >> 4;
        used |= used >> 8;
        used |= used >> 16;
        loop {
            let i = self.next_u32() & used;
            if i <= n {
                return i;
            }
        }
    }

    /** @brief `randExc()`: [0, 1). */
    pub fn exc(&mut self) -> f64 {
        f64::from(self.next_u32()) * (1.0 / 4_294_967_296.0)
    }

    /** @brief `urand(min, max)`: inclusive. */
    pub fn urand(&mut self, min: u32, max: u32) -> u32 {
        self.int_to(max.wrapping_sub(min)).wrapping_add(min)
    }

    /** @brief `irand(min, max)`: inclusive. */
    pub fn irand(&mut self, min: i32, max: i32) -> i32 {
        (self.int_to(max.wrapping_sub(min) as u32) as i32).wrapping_add(min)
    }

    /** @brief `frand(min, max)`: computed in double and narrowed, as `randExc(max - min) + min`. */
    pub fn frand(&mut self, min: f32, max: f32) -> f32 {
        (self.exc() * f64::from(max - min) + f64::from(min)) as f32
    }

    /** @brief `rand_norm()`. */
    pub fn rand_norm(&mut self) -> f64 {
        self.exc()
    }

    /** @brief `rand_chance()`: [0, 100). */
    pub fn rand_chance(&mut self) -> f64 {
        self.exc() * 100.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /** @brief The first words for one seed, as the C++ generator gives them (quirky twist included). */
    fn first_words() {
        let mut r = MtRand::from_u64(0x9E37_79B9_7F4A_7C15);
        let v: Vec<u32> = (0..3).map(|_| r.next_u32()).collect();
        assert_eq!(v, [1_445_781_112, 3_831_997_241, 3_951_234_171]);
    }
}
