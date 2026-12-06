/*!
 * @brief Reader for client database files (`.dbc`, "WDBC"), as `DBCFileLoader` reads them.
 *
 * A file is a header, fixed-size records and a string block. The format string decides each field's
 * width and meaning: `b`/`X` are 1 byte, every other code 4 bytes; `s` fields are offsets into the strings.
 */

use std::fmt;
use std::path::Path;

/** @brief `WDBC` in little-endian. */
const MAGIC: u32 = 0x4342_4457;

/** @brief Why a file could not be read. */
#[derive(Debug)]
pub enum DbcError {
    Io(std::io::Error),
    Format(String),
}

impl fmt::Display for DbcError {
    /** @brief Describes the failure. */
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "{e}"),
            Self::Format(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for DbcError {}

impl From<std::io::Error> for DbcError {
    /** @brief Wraps an I/O error. */
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

/** @brief One field value interpreted through the format string. */
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Int(u32),
    Float(f32),
    Byte(u8),
    Bool(bool),
    Text(String),
}

/** @brief A loaded file: records and strings in one block, plus field offsets. */
pub struct DbcFile {
    records: u32,
    fields: u32,
    record_size: u32,
    offsets: Vec<u32>,
    data: Vec<u8>,
    strings_at: usize,
}

/** @brief Reads a little-endian u32 at a byte offset. */
fn le32(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(data[at..at + 4].try_into().expect("4 bytes"))
}

impl DbcFile {
    /** @brief Reads a file; the format string sets field widths (`b`/`X` one byte, others four). */
    pub fn open(path: impl AsRef<Path>, format: &str) -> Result<Self, DbcError> {
        Self::parse(std::fs::read(path)?, format)
    }

    /** @brief Parses file bytes. */
    pub fn parse(bytes: Vec<u8>, format: &str) -> Result<Self, DbcError> {
        if bytes.len() < 20 || le32(&bytes, 0) != MAGIC {
            return Err(DbcError::Format("not a WDBC file".into()));
        }
        let (records, fields, record_size, string_size) = (
            le32(&bytes, 4),
            le32(&bytes, 8),
            le32(&bytes, 12),
            le32(&bytes, 16),
        );
        if format.len() != fields as usize {
            return Err(DbcError::Format(format!(
                "format has {} fields, file has {fields}",
                format.len()
            )));
        }
        let body = records as usize * record_size as usize + string_size as usize;
        if bytes.len() < 20 + body {
            return Err(DbcError::Format("file shorter than its header says".into()));
        }
        let mut offsets = Vec::with_capacity(fields as usize);
        let mut at = 0u32;
        for code in format.bytes() {
            offsets.push(at);
            at += if code == b'b' || code == b'X' { 1 } else { 4 };
        }
        let data = bytes[20..20 + body].to_vec();
        Ok(Self {
            records,
            fields,
            record_size,
            offsets,
            data,
            strings_at: records as usize * record_size as usize,
        })
    }

    /** @brief Number of records. */
    pub fn len(&self) -> usize {
        self.records as usize
    }

    /** @brief True when the file has no records. */
    pub fn is_empty(&self) -> bool {
        self.records == 0
    }

    /** @brief Number of fields per record. */
    pub fn fields(&self) -> usize {
        self.fields as usize
    }

    /** @brief Byte offset of a field. */
    fn at(&self, record: usize, field: usize) -> usize {
        record * self.record_size as usize + self.offsets[field] as usize
    }

    /** @brief Field as u32 (`getUInt`). */
    pub fn u32(&self, record: usize, field: usize) -> u32 {
        le32(&self.data, self.at(record, field))
    }

    /** @brief Field as f32 (`getFloat`). */
    pub fn f32(&self, record: usize, field: usize) -> f32 {
        f32::from_bits(self.u32(record, field))
    }

    /** @brief Field as u8 (`getUInt8`). */
    pub fn u8(&self, record: usize, field: usize) -> u8 {
        self.data[self.at(record, field)]
    }

    /** @brief String field: the text at the stored offset in the string block. */
    pub fn string(&self, record: usize, field: usize) -> String {
        let start = self.strings_at + self.u32(record, field) as usize;
        let block = &self.data[start.min(self.data.len())..];
        let end = block.iter().position(|&c| c == 0).unwrap_or(block.len());
        String::from_utf8_lossy(&block[..end]).into_owned()
    }

    /** @brief The fields a format string keeps (`x`/`X` skipped), interpreted by type. */
    pub fn values(&self, record: usize, format: &str) -> Vec<Value> {
        format
            .bytes()
            .enumerate()
            .filter_map(|(i, code)| match code {
                b'n' | b'i' | b'd' => Some(Value::Int(self.u32(record, i))),
                b'f' => Some(Value::Float(self.f32(record, i))),
                b'b' => Some(Value::Byte(self.u8(record, i))),
                b'l' => Some(Value::Bool(self.u32(record, i) != 0)),
                b's' => Some(Value::Text(self.string(record, i))),
                _ => None,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /** @brief A tiny WDBC file: two records of (id, float, string). */
    fn sample() -> Vec<u8> {
        let strings = b"\0Orc\0Undead\0";
        let mut out = Vec::new();
        for v in [MAGIC, 2, 3, 12, strings.len() as u32] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for (id, f, s) in [(2u32, 1.5f32, 1u32), (5, -2.0, 5)] {
            out.extend_from_slice(&id.to_le_bytes());
            out.extend_from_slice(&f.to_le_bytes());
            out.extend_from_slice(&s.to_le_bytes());
        }
        out.extend_from_slice(strings);
        out
    }

    #[test]
    /** @brief Fields read by type; the format string picks what is kept. */
    fn reads_records() {
        let file = DbcFile::parse(sample(), "nfs").expect("valid");
        assert_eq!(file.len(), 2);
        assert_eq!(
            file.values(1, "nfs"),
            vec![
                Value::Int(5),
                Value::Float(-2.0),
                Value::Text("Undead".into())
            ]
        );
        assert_eq!(
            file.values(0, "nxs"),
            vec![Value::Int(2), Value::Text("Orc".into())]
        );
        assert!(DbcFile::parse(sample(), "nf").is_err());
    }

    #[test]
    /** @brief The real ChrRaces.dbc of this server reads with the C++ format (skipped without data files). */
    fn reads_real_chr_races() {
        let path = "/home/dandyman/tortoise-wow/server/data/dbc/ChrRaces.dbc";
        if !Path::new(path).exists() {
            return;
        }
        let file = DbcFile::open(path, "niixiixxiixxixixissssssssxxxx").expect("loads");
        let undead = (0..file.len())
            .find(|&r| file.u32(r, 0) == 5)
            .expect("race 5");
        assert_eq!(file.string(undead, 17), "Undead");
    }
}
