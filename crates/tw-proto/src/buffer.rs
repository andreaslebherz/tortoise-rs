/*!
 * @brief Little-endian packet buffers, the `ByteBuffer` of the C++ server.
 */

use std::fmt;

/** @brief Read past the end of a packet. */
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Truncated {
    pub at: usize,
    pub wanted: usize,
    pub size: usize,
}

impl fmt::Display for Truncated {
    /** @brief Describes where the read failed. */
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "read of {} bytes at {} past packet end {}",
            self.wanted, self.at, self.size
        )
    }
}

impl std::error::Error for Truncated {}

/** @brief Cursor over packet bytes. */
pub struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    /** @brief Starts reading at the first byte. */
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    /** @brief Bytes not read yet. */
    pub fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    /** @brief The next n bytes. */
    pub fn bytes(&mut self, n: usize) -> Result<&'a [u8], Truncated> {
        if self.remaining() < n {
            return Err(Truncated {
                at: self.pos,
                wanted: n,
                size: self.data.len(),
            });
        }
        let out = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(out)
    }

    /** @brief A fixed-size array. */
    pub fn array<const N: usize>(&mut self) -> Result<[u8; N], Truncated> {
        Ok(self.bytes(N)?.try_into().expect("length checked"))
    }

    /** @brief u8. */
    pub fn u8(&mut self) -> Result<u8, Truncated> {
        Ok(self.bytes(1)?[0])
    }

    /** @brief Little-endian u16. */
    pub fn u16(&mut self) -> Result<u16, Truncated> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    /** @brief Little-endian u32. */
    pub fn u32(&mut self) -> Result<u32, Truncated> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    /** @brief Little-endian u64. */
    pub fn u64(&mut self) -> Result<u64, Truncated> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    /** @brief Little-endian f32. */
    pub fn f32(&mut self) -> Result<f32, Truncated> {
        Ok(f32::from_le_bytes(self.array()?))
    }

    /** @brief NUL-terminated string; a missing terminator reads to the end, as ByteBuffer does. */
    pub fn cstring(&mut self) -> Result<String, Truncated> {
        let rest = &self.data[self.pos..];
        let end = rest.iter().position(|&c| c == 0).unwrap_or(rest.len());
        let text = String::from_utf8_lossy(&rest[..end]).into_owned();
        self.pos += (end + 1).min(rest.len());
        Ok(text)
    }

    /** @brief Packed GUID: a mask byte, then one byte for each set bit. */
    pub fn packed_guid(&mut self) -> Result<u64, Truncated> {
        let mask = self.u8()?;
        let mut guid = 0u64;
        for i in 0..8 {
            if mask & (1 << i) != 0 {
                guid |= u64::from(self.u8()?) << (i * 8);
            }
        }
        Ok(guid)
    }
}

/** @brief Growing packet body. */
#[derive(Default, Clone)]
pub struct Writer {
    data: Vec<u8>,
}

impl Writer {
    /** @brief Empty body. */
    pub fn new() -> Self {
        Self::default()
    }

    /** @brief The written bytes. */
    pub fn into_bytes(self) -> Vec<u8> {
        self.data
    }

    /** @brief Raw bytes. */
    pub fn bytes(&mut self, b: &[u8]) -> &mut Self {
        self.data.extend_from_slice(b);
        self
    }

    /** @brief u8. */
    pub fn u8(&mut self, v: u8) -> &mut Self {
        self.data.push(v);
        self
    }

    /** @brief Little-endian u16. */
    pub fn u16(&mut self, v: u16) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }

    /** @brief Little-endian u32. */
    pub fn u32(&mut self, v: u32) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }

    /** @brief Little-endian u64. */
    pub fn u64(&mut self, v: u64) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }

    /** @brief Little-endian f32. */
    pub fn f32(&mut self, v: f32) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }

    /** @brief String with NUL terminator. */
    pub fn cstring(&mut self, s: &str) -> &mut Self {
        self.bytes(s.as_bytes()).u8(0)
    }

    /** @brief Packed GUID. */
    pub fn packed_guid(&mut self, guid: u64) -> &mut Self {
        let mut mask = 0u8;
        let mut bytes = Vec::with_capacity(8);
        for i in 0..8 {
            let b = (guid >> (i * 8)) as u8;
            if b != 0 {
                mask |= 1 << i;
                bytes.push(b);
            }
        }
        self.u8(mask).bytes(&bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /** @brief Values written read back; truncation is an error with position, not a panic. */
    fn roundtrip_and_truncation() {
        let mut w = Writer::new();
        w.u8(1)
            .u16(0x0203)
            .u32(0x0405_0607)
            .u64(9)
            .f32(1.5)
            .cstring("abc")
            .packed_guid(0xF130_0000_0000_1234);
        let bytes = w.into_bytes();
        let mut r = Reader::new(&bytes);
        assert_eq!(r.u8(), Ok(1));
        assert_eq!(r.u16(), Ok(0x0203));
        assert_eq!(r.u32(), Ok(0x0405_0607));
        assert_eq!(r.u64(), Ok(9));
        assert_eq!(r.f32(), Ok(1.5));
        assert_eq!(r.cstring().as_deref(), Ok("abc"));
        assert_eq!(r.packed_guid(), Ok(0xF130_0000_0000_1234));
        assert_eq!(r.remaining(), 0);
        assert!(r.u32().is_err());
    }
}
