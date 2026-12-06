/*!
 * @brief L1 parity: the header cipher matches the reference AuthCrypt (tests/crypt_cpp.txt from
 * tools/oracle/crypt_kat.cpp): 50 keys (some 39 bytes, as after a short session key) x 40 headers,
 * server headers encrypted (4 bytes) and client headers decrypted (6 bytes), state carried across headers.
 */

use tw_proto::crypt::HeaderCrypt;

/** @brief Hex to bytes. */
fn bytes(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"))
        .collect()
}

#[test]
/** @brief Every encrypted and decrypted header equals the C++ output. */
fn matches_cpp_authcrypt() {
    let mut current: Option<(Vec<u8>, HeaderCrypt, HeaderCrypt)> = None;
    let mut checked = 0;
    for line in include_str!("crypt_cpp.txt").lines() {
        let f: Vec<&str> = line.split(' ').collect();
        let key = bytes(f[0]);
        if current.as_ref().is_none_or(|(k, _, _)| *k != key) {
            current = Some((key.clone(), HeaderCrypt::new(&key), HeaderCrypt::new(&key)));
        }
        let (_, enc, dec) = current.as_mut().expect("set above");
        let plain = bytes(f[1]);
        let mut wire = plain.clone();
        enc.encrypt(&mut wire[..4]);
        let mut back = plain.clone();
        dec.decrypt(&mut back[..6]);
        assert_eq!(wire, bytes(f[2]), "encrypt, line {checked}");
        assert_eq!(back, bytes(f[3]), "decrypt, line {checked}");
        checked += 1;
    }
    assert_eq!(checked, 2000);
}
