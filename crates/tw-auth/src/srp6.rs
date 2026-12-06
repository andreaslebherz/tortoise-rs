/*!
 * @brief SRP6 as the 1.12 client speaks it (N 32 bytes, g = 7, k = 3, SHA-1), server and client side.
 *
 * Every hash input mirrors `AuthSocket.cpp`: big numbers enter hashes in minimal little-endian form.
 */

use num_bigint::BigUint;
use num_traits::Zero;
use sha1::{Digest, Sha1};

use crate::bignum::{from_hex, from_le, to_le_min, to_le_padded};
use crate::random::{RandomSource, random_number};

/** @brief Safe prime N of the 1.12 login protocol, big-endian hex. */
pub const N_HEX: &str = "894B645E89E1535BBDAD5B8B290650530801B18EBFBF5E8FAB3C82872A3E9BB7";
/** @brief Generator g. */
pub const G: u32 = 7;
/** @brief Fixed bytes the 1.12 client folds into its version proof (`VersionChallenge` in C++). */
pub const VERSION_CHALLENGE: [u8; 16] = [
    0xBA, 0xA3, 0x1E, 0x99, 0xA0, 0x0B, 0x21, 0x57, 0xFC, 0x37, 0x3F, 0xB3, 0x69, 0xCD, 0xD2, 0xF1,
];

/** @brief The group parameters N and g. */
pub struct Group {
    pub n: BigUint,
    pub g: BigUint,
}

impl Default for Group {
    /** @brief The 1.12 group. */
    fn default() -> Self {
        Self {
            n: from_hex(N_HEX),
            g: BigUint::from(G),
        }
    }
}

/** @brief SHA-1 over the concatenation of several byte slices. */
pub fn sha1(parts: &[&[u8]]) -> [u8; 20] {
    let mut h = Sha1::new();
    for part in parts {
        h.update(part);
    }
    h.finalize().into()
}

/** @brief SHA-1 over numbers in minimal little-endian form (`Sha1Hash::UpdateBigNumbers`). */
fn sha1_numbers(numbers: &[&BigUint]) -> [u8; 20] {
    let bytes: Vec<Vec<u8>> = numbers.iter().map(|n| to_le_min(n)).collect();
    let parts: Vec<&[u8]> = bytes.iter().map(Vec::as_slice).collect();
    sha1(&parts)
}

/** @brief `sha_pass_hash` as stored in `account`: SHA1(UPPER(user) ":" UPPER(pass)), uppercase hex. */
pub fn pass_hash_hex(user: &str, pass: &str) -> String {
    let digest = sha1(&[format!("{}:{}", user.to_uppercase(), pass.to_uppercase()).as_bytes()]);
    digest.iter().map(|b| format!("{b:02X}")).collect()
}

/** @brief Private key x = H(s, stored pass hash); the stored hex loses leading zero bytes, which are restored. */
fn private_x(pass_hash_hex: &str, s: &BigUint) -> BigUint {
    let le = to_le_min(&from_hex(pass_hash_hex));
    let mut digest = [0u8; 20];
    if le.len() <= 20 {
        digest[..le.len()].copy_from_slice(&le);
    }
    digest.reverse();
    from_le(&sha1(&[&to_le_min(s), &digest]))
}

/** @brief `_SetVSFields`: the password verifier v for salt s and the stored `sha_pass_hash`. */
pub fn verifier(group: &Group, pass_hash_hex: &str, s: &BigUint) -> BigUint {
    group.g.modpow(&private_x(pass_hash_hex, s), &group.n)
}

/** @brief Session key from S: SHA-1 of the even and odd bytes, interleaved to 40 bytes. */
fn interleave_key(s_value: &BigUint) -> BigUint {
    let t = to_le_padded(s_value, 32);
    let even: Vec<u8> = t.iter().step_by(2).copied().collect();
    let odd: Vec<u8> = t.iter().skip(1).step_by(2).copied().collect();
    let (he, ho) = (sha1(&[&even]), sha1(&[&odd]));
    let mut key = [0u8; 40];
    for i in 0..20 {
        key[i * 2] = he[i];
        key[i * 2 + 1] = ho[i];
    }
    from_le(&key)
}

/** @brief M1 = H(H(N) xor H(g), H(login), s, A, B, K), with every number in minimal form. */
fn client_evidence(
    group: &Group,
    login: &str,
    s: &BigUint,
    a: &BigUint,
    b: &BigUint,
    k: &BigUint,
) -> [u8; 20] {
    let hn = sha1_numbers(&[&group.n]);
    let hg = sha1_numbers(&[&group.g]);
    let mut x = [0u8; 20];
    for i in 0..20 {
        x[i] = hn[i] ^ hg[i];
    }
    let t3 = to_le_min(&from_le(&x));
    let user = sha1(&[login.as_bytes()]);
    sha1(&[
        &t3,
        &user,
        &to_le_min(s),
        &to_le_min(a),
        &to_le_min(b),
        &to_le_min(k),
    ])
}

/** @brief Server state between the logon challenge and the client's proof. */
pub struct ServerChallenge {
    pub s: BigUint,
    pub v: BigUint,
    b: BigUint,
    pub big_b: BigUint,
}

impl ServerChallenge {
    /** @brief Picks the private b (19 bytes, as the C++ server) and computes B = 3v + g^b mod N. */
    pub fn new(group: &Group, s: BigUint, v: BigUint, rng: &mut dyn RandomSource) -> Self {
        Self::with_private(group, s, v, random_number(rng, 19))
    }

    /** @brief Same as `new` with a given private b; known-answer tests use it to match the C++ vectors. */
    pub fn with_private(group: &Group, s: BigUint, v: BigUint, b: BigUint) -> Self {
        let big_b = (&v * 3u32 + group.g.modpow(&b, &group.n)) % &group.n;
        Self { s, v, b, big_b }
    }

    /**
     * @brief Checks the client's proof.
     * @return `None` when A is invalid (the connection is dropped), otherwise the session key, whether M1
     *         matched, and M2 for the reply.
     */
    pub fn verify(
        &self,
        group: &Group,
        login: &str,
        a_bytes: &[u8; 32],
        m1: &[u8; 20],
    ) -> Option<ServerProof> {
        let a = from_le(a_bytes);
        if a.is_zero() || (&a % &group.n).is_zero() {
            return None;
        }
        let u = from_le(&sha1_numbers(&[&a, &self.big_b]));
        let s_value = (&a * self.v.modpow(&u, &group.n)).modpow(&self.b, &group.n);
        let key = interleave_key(&s_value);
        let expected = client_evidence(group, login, &self.s, &a, &self.big_b, &key);
        let m2 = sha1_numbers(&[&a, &from_le(&expected), &key]);
        Some(ServerProof {
            key,
            accepted: &expected == m1,
            m2,
        })
    }
}

/** @brief Outcome of a logon proof. */
pub struct ServerProof {
    pub key: BigUint,
    pub accepted: bool,
    pub m2: [u8; 20],
}

/** @brief Reconnect check: R2 == SHA1(login, R1, server challenge, K), numbers in minimal form. */
pub fn reconnect_valid(
    login: &str,
    r1: &[u8; 16],
    challenge: &BigUint,
    key: &BigUint,
    r2: &[u8; 20],
) -> bool {
    &reconnect_hash(login, r1, challenge, key) == r2
}

/** @brief The reconnect proof hash both sides compute. */
pub fn reconnect_hash(login: &str, r1: &[u8; 16], challenge: &BigUint, key: &BigUint) -> [u8; 20] {
    sha1(&[
        login.as_bytes(),
        &to_le_min(&from_le(r1)),
        &to_le_min(challenge),
        &to_le_min(key),
    ])
}

/** @brief Client side of a login, for the headless test client. */
pub struct ClientProof {
    pub a: [u8; 32],
    pub m1: [u8; 20],
    pub key: BigUint,
    pub expected_m2: [u8; 20],
}

/** @brief Computes the client's A, M1, session key and the M2 it expects, from the server's challenge. */
pub fn client_proof(
    group: &Group,
    login: &str,
    password: &str,
    big_b: &BigUint,
    s: &BigUint,
    rng: &mut dyn RandomSource,
) -> ClientProof {
    let a = random_number(rng, 19);
    let big_a = group.g.modpow(&a, &group.n);
    let x_hash = private_x(&pass_hash_hex(login, password), s);
    let v = group.g.modpow(&x_hash, &group.n);
    let u = from_le(&sha1_numbers(&[&big_a, big_b]));
    let base = (big_b + &group.n * 3u32 - (&v * 3u32) % &group.n) % &group.n;
    let s_value = base.modpow(&(&a + &u * &x_hash), &group.n);
    let key = interleave_key(&s_value);
    let m1 = client_evidence(group, login, s, &big_a, big_b, &key);
    let expected_m2 = sha1_numbers(&[&big_a, &from_le(&m1), &key]);
    let mut a_bytes = [0u8; 32];
    a_bytes.copy_from_slice(&to_le_padded(&big_a, 32));
    ClientProof {
        a: a_bytes,
        m1,
        key,
        expected_m2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::random::SeededRandom;

    #[test]
    /** @brief A correct password is accepted and both sides agree on K and M2; a wrong one is refused. */
    fn roundtrip() {
        let group = Group::default();
        for seed in 0..50u64 {
            let mut rng = SeededRandom(seed);
            let s = random_number(&mut rng, 32);
            let v = verifier(&group, &pass_hash_hex("PLAYER", "secret"), &s);
            let server = ServerChallenge::new(&group, s.clone(), v, &mut rng);
            let client = client_proof(&group, "PLAYER", "secret", &server.big_b, &s, &mut rng);
            let proof = server
                .verify(&group, "PLAYER", &client.a, &client.m1)
                .expect("valid A");
            assert!(proof.accepted, "seed {seed}");
            assert_eq!(proof.key, client.key);
            assert_eq!(proof.m2, client.expected_m2);

            let wrong = client_proof(&group, "PLAYER", "nope", &server.big_b, &s, &mut rng);
            assert!(
                !server
                    .verify(&group, "PLAYER", &wrong.a, &wrong.m1)
                    .expect("valid A")
                    .accepted
            );
        }
    }

    #[test]
    /** @brief A = 0 and A = N are rejected, as the C++ safeguard does. */
    fn rejects_degenerate_a() {
        let group = Group::default();
        let mut rng = SeededRandom(1);
        let s = random_number(&mut rng, 32);
        let server = ServerChallenge::new(&group, s, BigUint::from(5u32), &mut rng);
        assert!(server.verify(&group, "X", &[0; 32], &[0; 20]).is_none());
        let mut n = [0u8; 32];
        n.copy_from_slice(&to_le_padded(&group.n, 32));
        assert!(server.verify(&group, "X", &n, &[0; 20]).is_none());
    }

    #[test]
    /** @brief The stored pass hash format matches what account tools write. */
    fn pass_hash() {
        // SHA1("TEST:TEST")
        assert_eq!(
            pass_hash_hex("test", "test"),
            "3D0D99423E31FCC67A6745EC89D70D700344BC76"
        );
    }
}
