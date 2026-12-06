/*!
 * @brief Test kit for the port: reads replay traces and finds the first tick where two runs differ.
 *
 * Trace format (text, one record per line, ticks non-decreasing, `#` lines are metadata):
 * - `T <tick> <map:inst> <count> <hash>`  state digest of one map at the end of a tick
 * - `E <tick> <map:inst> <guid> <hash>`   digest of one entity (detail traces only)
 * - `P <tick> <session> <count> <hash>`   digest of the packets sent to one session during a tick
 *
 * Hashes and GUIDs are hexadecimal; see docs/trace-format.md.
 */

use std::collections::BTreeMap;
use std::fmt;
use std::io::BufRead;

/** @brief What a trace record describes. Order is the report order. */
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Map,
    Packets,
    Entity,
}

/** @brief One trace line without its tick. Entity keys are `map:inst/guid`. */
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub kind: Kind,
    pub key: String,
    pub count: Option<u64>,
    pub hash: u64,
}

impl fmt::Display for Record {
    /** @brief Prints a record the way it appears in a trace, minus the tick. */
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let tag = match self.kind {
            Kind::Map => "T",
            Kind::Packets => "P",
            Kind::Entity => "E",
        };
        match self.count {
            Some(count) => write!(
                f,
                "{tag} {} count={count} hash={:016x}",
                self.key, self.hash
            ),
            None => write!(f, "{tag} {} hash={:016x}", self.key, self.hash),
        }
    }
}

/** @brief All records of one tick, keyed by kind and key. */
#[derive(Debug, Default, PartialEq, Eq)]
pub struct TickGroup {
    pub tick: u64,
    pub records: BTreeMap<(Kind, String), Record>,
}

/** @brief A malformed trace line, with its 1-based line number. */
#[derive(Debug, PartialEq, Eq)]
pub struct ParseError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for ParseError {
    /** @brief Formats as `line N: message`. */
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

/** @brief Parses a hexadecimal field, naming the field in the error. */
fn parse_hex(field: &str, what: &str) -> Result<u64, String> {
    u64::from_str_radix(field, 16).map_err(|_| format!("{what} is not hexadecimal: {field:?}"))
}

/** @brief Parses a decimal field, naming the field in the error. */
fn parse_dec(field: &str, what: &str) -> Result<u64, String> {
    field
        .parse()
        .map_err(|_| format!("{what} is not a number: {field:?}"))
}

/**
 * @brief Parses one trace line.
 * @return `Ok(None)` for blank and `#` lines, otherwise the tick and the record.
 */
pub fn parse_line(line: &str) -> Result<Option<(u64, Record)>, String> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return Ok(None);
    }
    let fields: Vec<&str> = line.split_ascii_whitespace().collect();
    let (kind, expected) = match fields[0] {
        "T" => (Kind::Map, 5),
        "P" => (Kind::Packets, 5),
        "E" => (Kind::Entity, 5),
        other => return Err(format!("unknown record type {other:?}")),
    };
    if fields.len() != expected {
        return Err(format!(
            "expected {expected} fields, found {}",
            fields.len()
        ));
    }
    let tick = parse_dec(fields[1], "tick")?;
    let record = match kind {
        Kind::Entity => {
            let guid = parse_hex(fields[3], "guid")?;
            Record {
                kind,
                key: format!("{}/{guid:016x}", fields[2]),
                count: None,
                hash: parse_hex(fields[4], "hash")?,
            }
        }
        Kind::Map | Kind::Packets => Record {
            kind,
            key: fields[2].to_owned(),
            count: Some(parse_dec(fields[3], "count")?),
            hash: parse_hex(fields[4], "hash")?,
        },
    };
    Ok(Some((tick, record)))
}

/** @brief Reads a trace one tick at a time, so traces larger than memory can be compared. */
pub struct TraceReader<R: BufRead> {
    input: R,
    line_no: usize,
    pending: Option<(u64, Record)>,
    last_tick: Option<u64>,
    buffer: String,
}

impl<R: BufRead> TraceReader<R> {
    /** @brief Wraps a buffered reader positioned at the start of a trace. */
    pub fn new(input: R) -> Self {
        Self {
            input,
            line_no: 0,
            pending: None,
            last_tick: None,
            buffer: String::new(),
        }
    }

    /** @brief Returns the next record, skipping metadata, or `None` at end of input. */
    fn next_record(&mut self) -> Result<Option<(u64, Record)>, ParseError> {
        if let Some(pending) = self.pending.take() {
            return Ok(Some(pending));
        }
        loop {
            self.buffer.clear();
            let read = self
                .input
                .read_line(&mut self.buffer)
                .map_err(|e| ParseError {
                    line: self.line_no + 1,
                    message: e.to_string(),
                })?;
            if read == 0 {
                return Ok(None);
            }
            self.line_no += 1;
            match parse_line(&self.buffer) {
                Ok(Some(found)) => return Ok(Some(found)),
                Ok(None) => continue,
                Err(message) => {
                    return Err(ParseError {
                        line: self.line_no,
                        message,
                    });
                }
            }
        }
    }

    /** @brief Collects every record of the next tick; ticks must not go backwards or repeat a key. */
    pub fn next_tick(&mut self) -> Result<Option<TickGroup>, ParseError> {
        let Some((tick, first)) = self.next_record()? else {
            return Ok(None);
        };
        if self.last_tick.is_some_and(|last| tick <= last) {
            return Err(ParseError {
                line: self.line_no,
                message: format!("tick {tick} is out of order or split"),
            });
        }
        self.last_tick = Some(tick);
        let mut group = TickGroup {
            tick,
            records: BTreeMap::new(),
        };
        let mut next = Some((tick, first));
        while let Some((t, record)) = next {
            if t != tick {
                self.pending = Some((t, record));
                break;
            }
            let key = (record.kind, record.key.clone());
            if group.records.insert(key, record).is_some() {
                return Err(ParseError {
                    line: self.line_no,
                    message: format!("duplicate record in tick {tick}"),
                });
            }
            next = self.next_record()?;
        }
        Ok(Some(group))
    }
}

/** @brief One difference between the two runs at the diverging tick. */
#[derive(Debug, PartialEq, Eq)]
pub enum Difference {
    OnlyInA(Record),
    OnlyInB(Record),
    Changed { a: Record, b: Record },
}

/** @brief Result of comparing two traces. */
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /** @brief Both traces hold the same records for every tick. */
    Identical { ticks: u64 },
    /** @brief First tick that differs, with every difference in it, map and packet records first. */
    Diverged {
        tick: u64,
        differences: Vec<Difference>,
    },
    /** @brief One trace has a tick the other lacks (a run stopped early or skipped a tick). */
    TickMismatch {
        tick_a: Option<u64>,
        tick_b: Option<u64>,
    },
}

/** @brief Lists the differences between two groups of the same tick, in report order. */
pub fn diff_groups(a: &TickGroup, b: &TickGroup) -> Vec<Difference> {
    let mut out = Vec::new();
    for (key, ra) in &a.records {
        match b.records.get(key) {
            None => out.push(Difference::OnlyInA(ra.clone())),
            Some(rb) if rb != ra => out.push(Difference::Changed {
                a: ra.clone(),
                b: rb.clone(),
            }),
            Some(_) => {}
        }
    }
    for (key, rb) in &b.records {
        if !a.records.contains_key(key) {
            out.push(Difference::OnlyInB(rb.clone()));
        }
    }
    out.sort_by(|x, y| sort_key(x).cmp(&sort_key(y)));
    out
}

/** @brief Report order of a difference: by kind, then key. */
fn sort_key(d: &Difference) -> (Kind, &str) {
    let r = match d {
        Difference::OnlyInA(r) | Difference::OnlyInB(r) | Difference::Changed { a: r, .. } => r,
    };
    (r.kind, r.key.as_str())
}

/** @brief Walks both traces in lockstep and stops at the first tick that differs. */
pub fn compare<A: BufRead, B: BufRead>(a: A, b: B) -> Result<Outcome, (char, ParseError)> {
    let mut ra = TraceReader::new(a);
    let mut rb = TraceReader::new(b);
    let mut ticks = 0;
    loop {
        let ga = ra.next_tick().map_err(|e| ('A', e))?;
        let gb = rb.next_tick().map_err(|e| ('B', e))?;
        match (ga, gb) {
            (None, None) => return Ok(Outcome::Identical { ticks }),
            (Some(ga), Some(gb)) if ga.tick == gb.tick => {
                let differences = diff_groups(&ga, &gb);
                if !differences.is_empty() {
                    return Ok(Outcome::Diverged {
                        tick: ga.tick,
                        differences,
                    });
                }
                ticks += 1;
            }
            (ga, gb) => {
                return Ok(Outcome::TickMismatch {
                    tick_a: ga.map(|g| g.tick),
                    tick_b: gb.map(|g| g.tick),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /** @brief Compares two in-memory traces. */
    fn run(a: &str, b: &str) -> Outcome {
        compare(a.as_bytes(), b.as_bytes()).expect("valid traces")
    }

    #[test]
    /** @brief Equal traces, metadata and blank lines ignored. */
    fn identical_traces() {
        let a = "# twtrace 1\nT 1 0:0 10 aa\nP 1 7 3 bb\n\nT 2 0:0 10 ab\n";
        let b = "# twtrace 1\n# seed=42\nT 1 0:0 10 aa\nP 1 7 3 bb\nT 2 0:0 10 ab\n";
        assert_eq!(run(a, b), Outcome::Identical { ticks: 2 });
    }

    #[test]
    /** @brief The first differing tick is reported with the map and the entity that changed. */
    fn first_divergence_names_entity() {
        let a = "T 1 0:0 2 aa\nE 1 0:0 f1 01\nE 1 0:0 f2 02\nT 2 0:0 2 ab\nE 2 0:0 f1 01\nE 2 0:0 f2 03\n";
        let b = "T 1 0:0 2 aa\nE 1 0:0 f1 01\nE 1 0:0 f2 02\nT 2 0:0 2 ac\nE 2 0:0 f1 01\nE 2 0:0 f2 04\nT 3 0:0 2 ff\n";
        let Outcome::Diverged { tick, differences } = run(a, b) else {
            panic!("expected divergence")
        };
        assert_eq!(tick, 2);
        assert_eq!(differences.len(), 2);
        assert!(matches!(&differences[0], Difference::Changed { a, .. } if a.kind == Kind::Map));
        assert!(
            matches!(&differences[1], Difference::Changed { a, .. } if a.key == "0:0/00000000000000f2")
        );
    }

    #[test]
    /** @brief A record present in only one run counts as a difference. */
    fn missing_session_record() {
        let differences = match run("T 1 0:0 1 aa\nP 1 7 1 bb\n", "T 1 0:0 1 aa\n") {
            Outcome::Diverged { differences, .. } => differences,
            other => panic!("unexpected {other:?}"),
        };
        assert!(matches!(&differences[0], Difference::OnlyInA(r) if r.kind == Kind::Packets));
    }

    #[test]
    /** @brief A run that stops early is reported as a tick mismatch, not as identical. */
    fn early_end_is_mismatch() {
        assert_eq!(
            run("T 1 0:0 1 aa\nT 2 0:0 1 ab\n", "T 1 0:0 1 aa\n"),
            Outcome::TickMismatch {
                tick_a: Some(2),
                tick_b: None
            }
        );
    }

    #[test]
    /** @brief Malformed lines and backwards ticks are errors with line numbers. */
    fn parse_errors() {
        assert!(parse_line("X 1 0:0 1 aa").is_err());
        assert!(parse_line("T 1 0:0 1 zz").is_err());
        assert!(parse_line("T 1 0:0 aa").is_err());
        let err = compare(
            "T 2 0:0 1 aa\nT 1 0:0 1 aa\n".as_bytes(),
            "T 2 0:0 1 aa\n".as_bytes(),
        )
        .unwrap_err();
        assert_eq!(err.0, 'A');
        assert_eq!(err.1.line, 2);
    }
}
