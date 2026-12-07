/*!
 * @brief Reads result columns the way the C++ `Field` class does: every value as text, converted with
 * `atol`, `atof` (double, then cast to float) or `sscanf("%llu")`. Loaders that must match C++ bit for bit
 * (spell floats, negative values in unsigned columns) use this instead of typed decoding.
 */

use mysql::{Row, Value};

/** @brief One result row as the C++ server sees it: NULL or text per column. */
pub struct CRow(Vec<Option<Vec<u8>>>);

impl CRow {
    /** @brief Converts a text-protocol row; NULL stays `None`. */
    pub fn new(row: Row) -> Self {
        Self(
            row.unwrap()
                .into_iter()
                .map(|v| match v {
                    Value::NULL => None,
                    Value::Bytes(b) => Some(b),
                    other => Some(other.as_sql(true).trim_matches('\'').as_bytes().to_vec()),
                })
                .collect(),
        )
    }

    /** @brief Number of columns. */
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /** @brief True for a row without columns. */
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /** @brief Raw text of a column, if not NULL. */
    pub fn text(&self, i: usize) -> Option<&[u8]> {
        self.0.get(i).and_then(|v| v.as_deref())
    }

    /** @brief `Field::GetInt32`: `atol`, truncated to 32 bits. */
    pub fn i32(&self, i: usize) -> i32 {
        self.text(i).map_or(0, |t| atol(t) as i32)
    }

    /** @brief `Field::GetUInt32`: `atol`, truncated to 32 bits (so -1 becomes 0xFFFFFFFF). */
    pub fn u32(&self, i: usize) -> u32 {
        self.text(i).map_or(0, |t| atol(t) as u32)
    }

    /** @brief `Field::GetUInt64`: `sscanf("%llu")` (a leading minus wraps). */
    pub fn u64(&self, i: usize) -> u64 {
        let Some(t) = self.text(i) else { return 0 };
        let s = std::str::from_utf8(t).unwrap_or("").trim_start();
        let (neg, digits) = match s.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, s.strip_prefix('+').unwrap_or(s)),
        };
        let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
        let v = digits[..end].parse::<u64>().unwrap_or(u64::MAX);
        if neg { v.wrapping_neg() } else { v }
    }

    /** @brief `Field::GetFloat`: `atof` (double), then cast to float. */
    pub fn f32(&self, i: usize) -> f32 {
        self.text(i).map_or(0.0, |t| atof(t) as f32)
    }

    /** @brief `Field::GetCppString`: the text, or empty for NULL. */
    pub fn string(&self, i: usize) -> String {
        self.text(i).map(|t| String::from_utf8_lossy(t).into_owned()).unwrap_or_default()
    }
}

/** @brief C `atol` on a 64-bit long: leading spaces, sign, digits; stops at the first other byte. */
fn atol(t: &[u8]) -> i64 {
    let mut i = 0;
    while i < t.len() && t[i].is_ascii_whitespace() {
        i += 1;
    }
    let neg = i < t.len() && t[i] == b'-';
    if i < t.len() && (t[i] == b'-' || t[i] == b'+') {
        i += 1;
    }
    let mut v: i64 = 0;
    while i < t.len() && t[i].is_ascii_digit() {
        v = v.wrapping_mul(10).wrapping_add(i64::from(t[i] - b'0'));
        i += 1;
    }
    if neg { v.wrapping_neg() } else { v }
}

/** @brief C `atof` for the decimal forms MySQL prints (sign, digits, point, exponent); Rust parsing is
 * correctly rounded like glibc's. */
fn atof(t: &[u8]) -> f64 {
    let s = std::str::from_utf8(t).unwrap_or("").trim_start();
    let b = s.as_bytes();
    let mut end = 0;
    if end < b.len() && (b[end] == b'-' || b[end] == b'+') {
        end += 1;
    }
    while end < b.len() && (b[end].is_ascii_digit() || b[end] == b'.') {
        end += 1;
    }
    if end < b.len() && (b[end] == b'e' || b[end] == b'E') {
        let mut e = end + 1;
        if e < b.len() && (b[e] == b'-' || b[e] == b'+') {
            e += 1;
        }
        if e < b.len() && b[e].is_ascii_digit() {
            while e < b.len() && b[e].is_ascii_digit() {
                e += 1;
            }
            end = e;
        }
    }
    s[..end].parse::<f64>().unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /** @brief The C conversions: wrap, truncate, stop at junk. */
    fn c_conversions() {
        assert_eq!(atol(b"-1") as u32, u32::MAX);
        assert_eq!(atol(b" 42abc"), 42);
        assert_eq!(atof(b"1.5e3"), 1500.0);
        assert_eq!(atof(b"-0.1") as f32, -0.1f32);
        assert_eq!(atof(b"x"), 0.0);
    }
}
