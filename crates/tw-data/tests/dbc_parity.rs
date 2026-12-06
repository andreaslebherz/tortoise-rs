/*!
 * @brief L2 data parity: every DBC file the C++ server loads reads to the same values in Rust.
 * Reference digests: tests/dbc_cpp.txt, written by tools/oracle/dbc_dump.cpp from this server's files.
 */

use std::path::Path;

use tw_data::dbc::{DbcFile, Value};
use tw_data::dbc_formats::DBC_FILES;

/** @brief Directory of this server's DBC files; the test is skipped where they are absent. */
const DBC_DIR: &str = "/home/dandyman/tortoise-wow/server/data/dbc";

/** @brief FNV-1a over bytes, continuing from h. */
fn fnv(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/** @brief Canonical digest of a file, exactly as dbc_dump.cpp computes it. */
fn digest(file: &DbcFile, format: &str) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for record in 0..file.len() {
        for (i, value) in file.values(record, format).into_iter().enumerate() {
            if i > 0 {
                h = fnv(h, b"\x1f");
            }
            let text = match value {
                Value::Int(v) => v.to_string(),
                Value::Float(v) => format!("{:08x}", v.to_bits()),
                Value::Byte(v) => v.to_string(),
                Value::Bool(v) => if v { "1" } else { "0" }.to_owned(),
                Value::Text(s) => s,
            };
            h = fnv(h, text.as_bytes());
        }
        h = fnv(h, b"\n");
    }
    h
}

#[test]
/** @brief Record counts and digests of all 43 files match the C++ loader. */
fn matches_cpp_loader() {
    if !Path::new(DBC_DIR).exists() {
        return;
    }
    let reference = include_str!("dbc_cpp.txt");
    let mut checked = 0;
    for line in reference.lines() {
        let parts: Vec<&str> = line.split(' ').collect();
        let (name, records, hash) = (parts[0], parts[1], parts[2]);
        let format = DBC_FILES
            .iter()
            .find(|(f, _)| *f == name)
            .expect("listed")
            .1;
        let file = DbcFile::open(Path::new(DBC_DIR).join(name), format).expect(name);
        assert_eq!(file.len().to_string(), records, "{name} record count");
        assert_eq!(
            format!("{:016x}", digest(&file, format)),
            hash,
            "{name} digest"
        );
        checked += 1;
    }
    assert_eq!(checked, DBC_FILES.len());
}
