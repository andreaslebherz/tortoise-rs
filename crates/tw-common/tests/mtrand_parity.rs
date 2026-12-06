/*!
 * @brief L1 parity: MtRand and the urand/irand/frand helpers draw exactly the numbers of the reference
 * MTRand (tests/mtrand_cpp.txt from tools/oracle/mtrand_kat.cpp): 30 seeds x 700 mixed draws.
 */

use tw_common::rng::MtRand;

#[test]
/** @brief Every draw equals the C++ draw. */
fn matches_cpp_mtrand() {
    let mut current: Option<(u64, MtRand)> = None;
    let mut checked = 0;
    for line in include_str!("mtrand_cpp.txt").lines() {
        let f: Vec<&str> = line.split(' ').collect();
        let seed: u64 = f[0].parse().expect("seed");
        if current.as_ref().is_none_or(|(s, _)| *s != seed) {
            current = Some((
                seed,
                MtRand::from_u64(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15)),
            ));
        }
        let r = &mut current.as_mut().expect("set above").1;
        let got = match f[1] {
            "int" => r.next_u32().to_string(),
            "int_to" => r.int_to(f[2].parse().expect("n")).to_string(),
            "exc" => format!("{:016x}", r.exc().to_bits()),
            "irand" => {
                let (lo, hi) = f[2].split_once(',').expect("range");
                r.irand(lo.parse().expect("lo"), hi.parse().expect("hi"))
                    .to_string()
            }
            "frand" => {
                let (lo, hi) = f[2].split_once(',').expect("range");
                let bits = |h: &str| f32::from_bits(u32::from_str_radix(h, 16).expect("hex"));
                format!("{:08x}", r.frand(bits(lo), bits(hi)).to_bits())
            }
            other => panic!("unknown kind {other}"),
        };
        assert_eq!(got, f[3], "line {checked}: {line}");
        checked += 1;
    }
    assert_eq!(checked, 21_000);
}
