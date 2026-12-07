/*!
 * @brief Update blocks decoded into values and encoded back byte for byte, as `Object::BuildMovementUpdate`,
 * `BuildValuesUpdate` and `PacketBuilder::WriteCreate` lay them out. Used by the kernel to build blocks and
 * by the test kit to read what the C++ server sent.
 */

use crate::buffer::{Reader, Truncated, Writer};
use crate::update::{MovementInfo, flag, kind, move_flag};

/** @brief `MOVEFLAG_SPLINE_ENABLED`: a living movement block carries the running spline. */
pub const SPLINE_ENABLED: u32 = 0x0040_0000;

/** @brief Spline flags that add a facing field (`MoveSplineFlag::Final_*`). */
mod spline_flag {
    pub const FINAL_POINT: u32 = 0x0001_0000;
    pub const FINAL_TARGET: u32 = 0x0002_0000;
    pub const FINAL_ANGLE: u32 = 0x0004_0000;
}

/** @brief How a spline ends facing (only one is written; angle wins over target over point, as in C++). */
#[derive(Clone, Debug, PartialEq)]
pub enum Facing {
    None,
    Angle(f32),
    Target(u64),
    Point([f32; 3]),
}

/** @brief A unit's running spline in a create block (`PacketBuilder::WriteCreate`). */
#[derive(Clone, Debug, PartialEq)]
pub struct SplineCreate {
    pub flags: u32,
    pub facing: Facing,
    pub time_passed: i32,
    pub duration: i32,
    pub id: u32,
    pub path: Vec<[f32; 3]>,
    pub final_destination: [f32; 3],
}

/** @brief Movement part of a unit: movement info, six speeds, the spline when one runs. */
#[derive(Clone, Debug, PartialEq)]
pub struct Living {
    pub info: MovementInfo,
    /** @brief Walk, run, run back, swim, swim back, turn rate. */
    pub speeds: [f32; 6],
    pub spline: Option<SplineCreate>,
}

/** @brief The movement section of create and movement blocks. */
#[derive(Clone, Debug, PartialEq)]
pub struct MovementBlock {
    pub flags: u8,
    pub living: Option<Living>,
    /** @brief Position (or a transport's stationary position) of a non-living object. */
    pub position: Option<[f32; 4]>,
    /** @brief The u32 after HIGHGUID (always 0 in C++). */
    pub high_guid: u32,
    /** @brief The u32 after ALL (always 1 in C++). */
    pub all: u32,
    /** @brief Victim of a melee-attacking unit (packed GUID, 0 when none). */
    pub victim: u64,
    /** @brief A transport's path progress, or the server's ms time for other TRANSPORT-flagged objects. */
    pub transport_time: u32,
}

/** @brief Update fields of a block: raw mask words (as sent) and the values of the set bits in order. */
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Values {
    pub mask: Vec<u32>,
    pub values: Vec<u32>,
}

impl Values {
    /** @brief Field indexes with their values. */
    pub fn fields(&self) -> impl Iterator<Item = (usize, u32)> + '_ {
        let indexes = self.mask.iter().enumerate().flat_map(|(w, &word)| {
            (0..32)
                .filter(move |b| word & (1 << b) != 0)
                .map(move |b| w * 32 + b)
        });
        indexes.zip(self.values.iter().copied())
    }
}

/** @brief One update block. */
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Values {
        guid: u64,
        values: Values,
    },
    Movement {
        guid: u64,
        movement: MovementBlock,
    },
    /** @brief CREATE_OBJECT or CREATE_OBJECT2 (`kind`). */
    Create {
        kind: u8,
        guid: u64,
        type_id: u8,
        movement: MovementBlock,
        values: Values,
    },
    OutOfRange(Vec<u64>),
    NearObjects(Vec<u64>),
}

/** @brief A whole update payload: transport flag and blocks in order. */
#[derive(Clone, Debug, PartialEq)]
pub struct Payload {
    pub has_transport: bool,
    pub blocks: Vec<Block>,
}

/** @brief Decoding error: truncated data or an unknown block type. */
#[derive(Debug, PartialEq, Eq)]
pub enum DecodeError {
    Truncated,
    UnknownBlock(u8),
    TrailingBytes(usize),
}

impl From<Truncated> for DecodeError {
    fn from(_: Truncated) -> Self {
        Self::Truncated
    }
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl MovementInfo {
    /** @brief Reads what `write` writes. */
    pub fn read(r: &mut Reader) -> Result<Self, Truncated> {
        let mut m = Self {
            flags: r.u32()?,
            time: r.u32()?,
            ..Self::default()
        };
        for v in &mut m.pos {
            *v = r.f32()?;
        }
        if m.flags & move_flag::ON_TRANSPORT != 0 {
            let guid = r.u64()?;
            let mut tpos = [0.0; 4];
            for v in &mut tpos {
                *v = r.f32()?;
            }
            m.transport = Some((guid, tpos));
        }
        if m.flags & move_flag::SWIMMING != 0 {
            m.pitch = r.f32()?;
        }
        m.fall_time = r.u32()?;
        if m.flags & move_flag::JUMPING != 0 {
            for v in &mut m.jump {
                *v = r.f32()?;
            }
        }
        if m.flags & move_flag::SPLINE_ELEVATION != 0 {
            m.spline_elevation = r.f32()?;
        }
        Ok(m)
    }
}

/** @brief Reads three floats. */
fn vec3(r: &mut Reader) -> Result<[f32; 3], Truncated> {
    Ok([r.f32()?, r.f32()?, r.f32()?])
}

/** @brief Writes three floats. */
fn put_vec3(w: &mut Writer, v: [f32; 3]) {
    w.f32(v[0]).f32(v[1]).f32(v[2]);
}

impl SplineCreate {
    /** @brief Reads a spline written by `write`. */
    fn read(r: &mut Reader) -> Result<Self, Truncated> {
        let flags = r.u32()?;
        let facing = if flags & spline_flag::FINAL_ANGLE != 0 {
            Facing::Angle(r.f32()?)
        } else if flags & spline_flag::FINAL_TARGET != 0 {
            Facing::Target(r.u64()?)
        } else if flags & spline_flag::FINAL_POINT != 0 {
            Facing::Point(vec3(r)?)
        } else {
            Facing::None
        };
        let time_passed = r.u32()? as i32;
        let duration = r.u32()? as i32;
        let id = r.u32()?;
        let nodes = r.u32()? as usize;
        if nodes > r.remaining() / 12 {
            return Err(Truncated {
                at: 0,
                wanted: nodes * 12,
                size: r.remaining(),
            });
        }
        let path = (0..nodes).map(|_| vec3(r)).collect::<Result<_, _>>()?;
        Ok(Self {
            flags,
            facing,
            time_passed,
            duration,
            id,
            path,
            final_destination: vec3(r)?,
        })
    }

    /** @brief Writes the spline as `PacketBuilder::WriteCreate`. */
    fn write(&self, w: &mut Writer) {
        w.u32(self.flags);
        match &self.facing {
            Facing::Angle(a) => {
                w.f32(*a);
            }
            Facing::Target(t) => {
                w.u64(*t);
            }
            Facing::Point(p) => put_vec3(w, *p),
            Facing::None => {}
        }
        w.u32(self.time_passed as u32)
            .u32(self.duration as u32)
            .u32(self.id)
            .u32(self.path.len() as u32);
        for p in &self.path {
            put_vec3(w, *p);
        }
        put_vec3(w, self.final_destination);
    }
}

impl MovementBlock {
    /** @brief Reads a movement section. */
    pub fn read(r: &mut Reader) -> Result<Self, Truncated> {
        let flags = r.u8()?;
        let mut block = Self {
            flags,
            living: None,
            position: None,
            high_guid: 0,
            all: 0,
            victim: 0,
            transport_time: 0,
        };
        if flags & flag::LIVING != 0 {
            let info = MovementInfo::read(r)?;
            let mut speeds = [0.0; 6];
            for s in &mut speeds {
                *s = r.f32()?;
            }
            let spline = if info.flags & SPLINE_ENABLED != 0 {
                Some(SplineCreate::read(r)?)
            } else {
                None
            };
            block.living = Some(Living {
                info,
                speeds,
                spline,
            });
        } else if flags & flag::HAS_POSITION != 0 {
            block.position = Some([r.f32()?, r.f32()?, r.f32()?, r.f32()?]);
        }
        if flags & flag::HIGHGUID != 0 {
            block.high_guid = r.u32()?;
        }
        if flags & flag::ALL != 0 {
            block.all = r.u32()?;
        }
        if flags & flag::MELEE_ATTACKING != 0 {
            block.victim = r.packed_guid()?;
        }
        if flags & flag::TRANSPORT != 0 {
            block.transport_time = r.u32()?;
        }
        Ok(block)
    }

    /** @brief Writes the section as `Object::BuildMovementUpdate`. */
    pub fn write(&self, w: &mut Writer) {
        w.u8(self.flags);
        if self.flags & flag::LIVING != 0 {
            let living = self
                .living
                .as_ref()
                .expect("LIVING flag without living data");
            living.info.write(w);
            for s in living.speeds {
                w.f32(s);
            }
            if living.info.flags & SPLINE_ENABLED != 0
                && let Some(spline) = &living.spline
            {
                spline.write(w);
            }
            }
        } else if self.flags & flag::HAS_POSITION != 0 {
            for v in self.position.unwrap_or_default() {
                w.f32(v);
            }
        }
        if self.flags & flag::HIGHGUID != 0 {
            w.u32(self.high_guid);
        }
        if self.flags & flag::ALL != 0 {
            w.u32(self.all);
        }
        if self.flags & flag::MELEE_ATTACKING != 0 {
            w.packed_guid(self.victim);
        }
        if self.flags & flag::TRANSPORT != 0 {
            w.u32(self.transport_time);
        }
    }
}

impl Values {
    /** @brief Reads block count, mask words and one value per set bit. */
    fn read(r: &mut Reader) -> Result<Self, Truncated> {
        let blocks = r.u8()? as usize;
        let mask = (0..blocks)
            .map(|_| r.u32())
            .collect::<Result<Vec<_>, _>>()?;
        let count: u32 = mask.iter().map(|m| m.count_ones()).sum();
        let values = (0..count).map(|_| r.u32()).collect::<Result<_, _>>()?;
        Ok(Self { mask, values })
    }

    /** @brief Writes what `read` reads. */
    fn write(&self, w: &mut Writer) {
        w.u8(self.mask.len() as u8);
        for m in &self.mask {
            w.u32(*m);
        }
        for v in &self.values {
            w.u32(*v);
        }
    }
}

/** @brief Reads a GUID list (count, packed GUIDs). */
fn guid_list(r: &mut Reader) -> Result<Vec<u64>, Truncated> {
    let n = r.u32()? as usize;
    if n > r.remaining() {
        return Err(Truncated {
            at: 0,
            wanted: n,
            size: r.remaining(),
        });
    }
    (0..n).map(|_| r.packed_guid()).collect()
}

impl Block {
    /** @brief Reads one block. */
    pub fn read(r: &mut Reader) -> Result<Self, DecodeError> {
        let block_kind = r.u8()?;
        Ok(match block_kind {
            kind::VALUES => Self::Values {
                guid: r.packed_guid()?,
                values: Values::read(r)?,
            },
            kind::MOVEMENT => Self::Movement {
                // C++ writes the full 8-byte GUID here, not a packed one.
                guid: r.u64()?,
                movement: MovementBlock::read(r)?,
            },
            kind::CREATE_OBJECT | kind::CREATE_OBJECT2 => Self::Create {
                kind: block_kind,
                guid: r.packed_guid()?,
                type_id: r.u8()?,
                movement: MovementBlock::read(r)?,
                values: Values::read(r)?,
            },
            kind::OUT_OF_RANGE_OBJECTS => Self::OutOfRange(guid_list(r)?),
            kind::NEAR_OBJECTS => Self::NearObjects(guid_list(r)?),
            other => return Err(DecodeError::UnknownBlock(other)),
        })
    }

    /** @brief Writes the block. */
    pub fn write(&self, w: &mut Writer) {
        match self {
            Self::Values { guid, values } => {
                w.u8(kind::VALUES).packed_guid(*guid);
                values.write(w);
            }
            Self::Movement { guid, movement } => {
                w.u8(kind::MOVEMENT).u64(*guid);
                movement.write(w);
            }
            Self::Create {
                kind,
                guid,
                type_id,
                movement,
                values,
            } => {
                w.u8(*kind).packed_guid(*guid).u8(*type_id);
                movement.write(w);
                values.write(w);
            }
            Self::OutOfRange(guids) | Self::NearObjects(guids) => {
                let k = if matches!(self, Self::OutOfRange(_)) {
                    kind::OUT_OF_RANGE_OBJECTS
                } else {
                    kind::NEAR_OBJECTS
                };
                w.u8(k).u32(guids.len() as u32);
                for g in guids {
                    w.packed_guid(*g);
                }
            }
        }
    }
}

impl Payload {
    /** @brief Decodes an uncompressed update payload completely. */
    pub fn read(data: &[u8]) -> Result<Self, DecodeError> {
        let mut r = Reader::new(data);
        let count = r.u32()?;
        let has_transport = r.u8()? != 0;
        let blocks = (0..count)
            .map(|_| Block::read(&mut r))
            .collect::<Result<_, _>>()?;
        if r.remaining() > 0 {
            return Err(DecodeError::TrailingBytes(r.remaining()));
        }
        Ok(Self {
            has_transport,
            blocks,
        })
    }

    /** @brief Encodes the payload. */
    pub fn write(&self) -> Vec<u8> {
        let mut w = Writer::new();
        w.u32(self.blocks.len() as u32)
            .u8(u8::from(self.has_transport));
        for b in &self.blocks {
            b.write(&mut w);
        }
        w.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /** @brief A living create block with a spline and a values block survive a round trip. */
    fn roundtrip() {
        let payload = Payload {
            has_transport: false,
            blocks: vec![
                Block::Create {
                    kind: kind::CREATE_OBJECT2,
                    guid: 0xF130_0010_A600_B6E9,
                    type_id: 3,
                    movement: MovementBlock {
                        flags: flag::LIVING | flag::ALL | flag::MELEE_ATTACKING,
                        living: Some(Living {
                            info: MovementInfo {
                                flags: SPLINE_ENABLED | 1,
                                time: 1234,
                                pos: [1.0, 2.0, 3.0, 0.5],
                                ..MovementInfo::default()
                            },
                            speeds: [2.5, 7.0, 4.5, 4.722, 2.5, 3.14],
                            spline: Some(SplineCreate {
                                flags: spline_flag::FINAL_TARGET | 0x100,
                                facing: Facing::Target(42),
                                time_passed: 100,
                                duration: 900,
                                id: 77,
                                path: vec![[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]],
                                final_destination: [4.0, 5.0, 6.0],
                            }),
                        }),
                        position: None,
                        high_guid: 0,
                        all: 1,
                        victim: 0x0001,
                        transport_time: 0,
                    },
                    values: Values {
                        mask: vec![0b1011, 0],
                        values: vec![9, 8, 7],
                    },
                },
                Block::Values {
                    guid: 5,
                    values: Values {
                        mask: vec![2],
                        values: vec![3],
                    },
                },
                Block::OutOfRange(vec![1, 2]),
            ],
        };
        let bytes = payload.write();
        assert_eq!(Payload::read(&bytes).expect("decodes"), payload);
        let fields: Vec<_> = match &payload.blocks[0] {
            Block::Create { values, .. } => values.fields().collect(),
            _ => unreachable!(),
        };
        assert_eq!(fields, vec![(0, 9), (1, 8), (3, 7)]);
    }
}
