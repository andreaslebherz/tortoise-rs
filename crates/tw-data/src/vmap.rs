/*!
 * @brief Collision geometry of buildings, trees and props (`vmaps/`, "VMAP_6.0"): line of sight and
 * indoor ground height, as `VMapManager2`/`StaticMapTree` answer them.
 *
 * Every float operation keeps the order of the C++ code (and of the G3D maths it uses) so answers are
 * bit for bit the same as the reference built without fused multiply-adds.
 */

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/** @brief Height when nothing was hit (`VMAP_INVALID_HEIGHT_VALUE`). */
pub const INVALID_HEIGHT_VALUE: f32 = -200_000.0;

/** @brief Model flags. */
pub mod flag {
    pub const M2: u32 = 1;
    pub const HAS_BOUND: u32 = 1 << 2;
    pub const NO_BREAK_LOS: u32 = 1 << 3;
}

/** @brief Props that wrongly block sight in the extracted data (the C++ hack list). */
const NO_LOS_M2S: [&str; 2] = ["brokengateside01.m2", "brokengateside02.m2"];

/** @brief Point or direction (`G3D::Vector3`). */
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    /** @brief New vector. */
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
    /** @brief Component by index. */
    fn get(self, i: usize) -> f32 {
        [self.x, self.y, self.z][i]
    }
    /** @brief Component-wise difference. */
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
    /** @brief Scaled by f. */
    fn scale(self, f: f32) -> Self {
        Self::new(self.x * f, self.y * f, self.z * f)
    }
    /** @brief Divided by s; G3D multiplies by the reciprocal, so this does too. */
    fn div(self, s: f32) -> Self {
        self.scale(1.0 / s)
    }
    /** @brief Dot product. */
    fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    /** @brief Cross product. */
    fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }
    /** @brief Length. */
    fn magnitude(self) -> f32 {
        (self.x * self.x + self.y * self.y + self.z * self.z).sqrt()
    }
}

/** @brief 3x3 matrix, row-major (`G3D::Matrix3`). */
#[derive(Clone, Copy, Debug, Default)]
struct Mat3([[f32; 3]; 3]);

impl Mat3 {
    /** @brief Product of two matrices. */
    fn mul(&self, o: &Self) -> Self {
        let mut r = [[0f32; 3]; 3];
        for (i, row) in r.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().enumerate() {
                *cell =
                    self.0[i][0] * o.0[0][j] + self.0[i][1] * o.0[1][j] + self.0[i][2] * o.0[2][j];
            }
        }
        Self(r)
    }
    /** @brief Matrix times column vector. */
    fn apply(&self, v: Vec3) -> Vec3 {
        let row = |r: usize| self.0[r][0] * v.x + self.0[r][1] * v.y + self.0[r][2] * v.z;
        Vec3::new(row(0), row(1), row(2))
    }
    /** @brief `Matrix3::fromEulerAnglesZYX`. */
    fn from_euler_zyx(yaw: f32, pitch: f32, roll: f32) -> Self {
        let (c, s) = (yaw.cos(), yaw.sin());
        let z = Self([[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]]);
        let (c, s) = (pitch.cos(), pitch.sin());
        let y = Self([[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]]);
        let (c, s) = (roll.cos(), roll.sin());
        let x = Self([[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]]);
        z.mul(&y.mul(&x))
    }
    /** @brief `Matrix3::inverse()` by cofactors; the zero matrix when singular. */
    fn inverse(&self) -> Self {
        let e = &self.0;
        let mut r = [
            [
                e[1][1] * e[2][2] - e[1][2] * e[2][1],
                e[0][2] * e[2][1] - e[0][1] * e[2][2],
                e[0][1] * e[1][2] - e[0][2] * e[1][1],
            ],
            [
                e[1][2] * e[2][0] - e[1][0] * e[2][2],
                e[0][0] * e[2][2] - e[0][2] * e[2][0],
                e[0][2] * e[1][0] - e[0][0] * e[1][2],
            ],
            [
                e[1][0] * e[2][1] - e[1][1] * e[2][0],
                e[0][1] * e[2][0] - e[0][0] * e[2][1],
                e[0][0] * e[1][1] - e[0][1] * e[1][0],
            ],
        ];
        let det = e[0][0] * r[0][0] + e[0][1] * r[1][0] + e[0][2] * r[2][0];
        if det.abs() <= 1e-6 {
            return Self::default();
        }
        let inv = 1.0 / det;
        for row in &mut r {
            for cell in row {
                *cell *= inv;
            }
        }
        Self(r)
    }
}

/** @brief Axis-aligned box (`G3D::AABox`). */
#[derive(Clone, Copy, Debug, Default)]
pub struct AaBox {
    pub lo: Vec3,
    pub hi: Vec3,
}

impl AaBox {
    /** @brief Point inside or on the box. */
    fn contains(&self, p: Vec3) -> bool {
        p.x >= self.lo.x
            && p.y >= self.lo.y
            && p.z >= self.lo.z
            && p.x <= self.hi.x
            && p.y <= self.hi.y
            && p.z <= self.hi.z
    }
}

/** @brief Ray with unit direction (`G3D::Ray`). */
#[derive(Clone, Copy, Debug)]
pub struct Ray {
    origin: Vec3,
    dir: Vec3,
}

impl Ray {
    /** @brief Ray from origin along a unit direction. */
    pub fn new(origin: Vec3, dir: Vec3) -> Self {
        Self { origin, dir }
    }

    /** @brief Whether the ray meets the box (`intersectionTime(AABox) != inf`, Woo's algorithm). */
    #[allow(clippy::needless_range_loop)] // parallel per-axis arrays, as in the C++ code
    fn meets(&self, b: &AaBox) -> bool {
        let (origin, dir) = (self.origin, self.dir);
        let mut inside = true;
        let mut max_t = [-1.0f32; 3];
        let mut location = [0f32; 3];
        for i in 0..3 {
            let (o, d) = (origin.get(i), dir.get(i));
            if o < b.lo.get(i) {
                location[i] = b.lo.get(i);
                inside = false;
                if d.to_bits() != 0 {
                    max_t[i] = (b.lo.get(i) - o) / d;
                }
            } else if o > b.hi.get(i) {
                location[i] = b.hi.get(i);
                inside = false;
                if d.to_bits() != 0 {
                    max_t[i] = (b.hi.get(i) - o) / d;
                }
            }
        }
        if inside {
            return true;
        }
        let mut plane = 0;
        if max_t[1] > max_t[plane] {
            plane = 1;
        }
        if max_t[2] > max_t[plane] {
            plane = 2;
        }
        if max_t[plane].to_bits() & 0x8000_0000 != 0 {
            return false;
        }
        for i in 0..3 {
            if i != plane {
                location[i] = origin.get(i) + max_t[plane] * dir.get(i);
                if location[i] < b.lo.get(i) || location[i] > b.hi.get(i) {
                    return false;
                }
            }
        }
        true
    }
}

/** @brief Little-endian cursor over a file. */
struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    /** @brief Next n bytes. */
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let out = self.data.get(self.pos..self.pos + n)?;
        self.pos += n;
        Some(out)
    }
    /** @brief u32. */
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    /** @brief u16. */
    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }
    /** @brief f32. */
    fn f32(&mut self) -> Option<f32> {
        self.u32().map(f32::from_bits)
    }
    /** @brief Three f32. */
    fn vec3(&mut self) -> Option<Vec3> {
        Some(Vec3::new(self.f32()?, self.f32()?, self.f32()?))
    }
    /** @brief Box as low and high corners. */
    fn aabox(&mut self) -> Option<AaBox> {
        Some(AaBox {
            lo: self.vec3()?,
            hi: self.vec3()?,
        })
    }
    /** @brief A run of u32. */
    fn u32s(&mut self, n: usize) -> Option<Vec<u32>> {
        (0..n).map(|_| self.u32()).collect()
    }
    /** @brief Fixed chunk tag; fails when it differs. */
    fn tag(&mut self, expected: &[u8]) -> Option<()> {
        (self.take(expected.len())? == expected).then_some(())
    }
}

/** @brief Bounding interval hierarchy (`BIH`): the spatial index of spawns, groups and triangles. */
#[derive(Default)]
struct Bih {
    tree: Vec<u32>,
    objects: Vec<u32>,
    bounds: AaBox,
}

/** @brief `G3D::fuzzyNe(a, 0)`. */
fn fuzzy_ne_zero(a: f32) -> bool {
    let eps = |a: f32| {
        let aa = a.abs() + 1.0;
        if aa == f32::INFINITY {
            0.00001
        } else {
            0.00001 * aa
        }
    };
    !(a == 0.0 || a.abs() <= eps(a))
}

impl Bih {
    /** @brief `BIH::readFromFile`. */
    fn read(c: &mut Cursor) -> Option<Self> {
        let bounds = c.aabox()?;
        let n = c.u32()? as usize;
        let tree = c.u32s(n)?;
        let m = c.u32()? as usize;
        let objects = c.u32s(m)?;
        Some(Self {
            tree,
            objects,
            bounds,
        })
    }

    /** @brief Visits leaves the ray passes through, nearest first, as `BIH::intersectRay`. */
    #[allow(clippy::needless_range_loop)] // parallel per-axis arrays, as in the C++ code
    fn intersect_ray(
        &self,
        r: &Ray,
        max_dist: &mut f32,
        stop_at_first: bool,
        mut hit: impl FnMut(&Ray, u32, &mut f32, bool) -> bool,
    ) {
        let (org, dir) = (r.origin, r.dir);
        let (mut imin, mut imax) = (-1.0f32, -1.0f32);
        let mut inv = [0f32; 3];
        for i in 0..3 {
            inv[i] = 1.0 / dir.get(i);
            if fuzzy_ne_zero(dir.get(i)) {
                let mut t1 = (self.bounds.lo.get(i) - org.get(i)) * inv[i];
                let mut t2 = (self.bounds.hi.get(i) - org.get(i)) * inv[i];
                if t1 > t2 {
                    std::mem::swap(&mut t1, &mut t2);
                }
                if t1 > imin {
                    imin = t1;
                }
                if t2 < imax || imax < 0.0 {
                    imax = t2;
                }
                if imax <= 0.0 || imin >= *max_dist {
                    return;
                }
            }
        }
        if imin > imax {
            return;
        }
        imin = imin.max(0.0);
        imax = imax.min(*max_dist);
        let mut front = [0usize; 3];
        let mut back = [0usize; 3];
        let mut front3 = [0usize; 3];
        let mut back3 = [0usize; 3];
        for i in 0..3 {
            let f = (dir.get(i).to_bits() >> 31) as usize;
            front[i] = f + 1;
            back[i] = (f ^ 1) + 1;
            front3[i] = f * 3;
            back3[i] = (f ^ 1) * 3;
        }
        let bits = |i: usize| f32::from_bits(self.tree[i]);
        let mut stack: Vec<(usize, f32, f32)> = Vec::with_capacity(64);
        let mut node = 0usize;
        loop {
            loop {
                let tn = self.tree[node];
                let axis = ((tn & (3 << 30)) >> 30) as usize;
                let bvh2 = tn & (1 << 29) != 0;
                let offset = (tn & !(7 << 29)) as usize;
                if !bvh2 {
                    if axis < 3 {
                        let tf = (bits(node + front[axis]) - org.get(axis)) * inv[axis];
                        let tb = (bits(node + back[axis]) - org.get(axis)) * inv[axis];
                        if tf < imin && tb > imax {
                            break;
                        }
                        let back_node = offset + back3[axis];
                        node = back_node;
                        if tf < imin {
                            imin = if tb >= imin { tb } else { imin };
                            continue;
                        }
                        node = offset + front3[axis];
                        if tb > imax {
                            imax = if tf <= imax { tf } else { imax };
                            continue;
                        }
                        stack.push((back_node, if tb >= imin { tb } else { imin }, imax));
                        imax = if tf <= imax { tf } else { imax };
                        continue;
                    }
                    let mut n = self.tree[node + 1] as i32;
                    let mut o = offset;
                    while n > 0 {
                        let did_hit = hit(r, self.objects[o], max_dist, stop_at_first);
                        if stop_at_first && did_hit {
                            return;
                        }
                        n -= 1;
                        o += 1;
                    }
                    break;
                }
                if axis > 2 {
                    return;
                }
                let tf = (bits(node + front[axis]) - org.get(axis)) * inv[axis];
                let tb = (bits(node + back[axis]) - org.get(axis)) * inv[axis];
                node = offset;
                imin = if tf >= imin { tf } else { imin };
                imax = if tb <= imax { tb } else { imax };
                if imin > imax {
                    break;
                }
            }
            loop {
                let Some((n, near, far)) = stack.pop() else {
                    return;
                };
                imin = near;
                if *max_dist < imin {
                    continue;
                }
                node = n;
                imax = far;
                break;
            }
        }
    }

    /** @brief Visits every leaf object whose cell contains the point, as `BIH::intersectPoint`. */
    fn intersect_point(&self, p: Vec3, mut visit: impl FnMut(Vec3, u32)) {
        if !self.bounds.contains(p) {
            return;
        }
        let bits = |i: usize| f32::from_bits(self.tree[i]);
        let mut stack: Vec<usize> = Vec::with_capacity(64);
        let mut node = 0usize;
        loop {
            loop {
                let tn = self.tree[node];
                let axis = ((tn & (3 << 30)) >> 30) as usize;
                let bvh2 = tn & (1 << 29) != 0;
                let offset = (tn & !(7 << 29)) as usize;
                if !bvh2 {
                    if axis < 3 {
                        let (tl, tr) = (bits(node + 1), bits(node + 2));
                        if tl < p.get(axis) && tr > p.get(axis) {
                            break;
                        }
                        let right = offset + 3;
                        node = right;
                        if tl < p.get(axis) {
                            continue;
                        }
                        node = offset;
                        if tr > p.get(axis) {
                            continue;
                        }
                        stack.push(right);
                        continue;
                    }
                    let mut n = self.tree[node + 1] as i32;
                    let mut o = offset;
                    while n > 0 {
                        visit(p, self.objects[o]);
                        n -= 1;
                        o += 1;
                    }
                    break;
                }
                if axis > 2 {
                    return;
                }
                let (tl, tr) = (bits(node + 1), bits(node + 2));
                node = offset;
                if tl > p.get(axis) || tr < p.get(axis) {
                    break;
                }
            }
            let Some(n) = stack.pop() else {
                return;
            };
            node = n;
        }
    }
}

/** @brief Möller-Trumbore with the C++ epsilon and comparisons (`IntersectTriangle`). */
fn intersect_triangle(t: [u32; 3], v: &[Vec3], ray: &Ray, distance: &mut f32) -> bool {
    let p0 = v[t[0] as usize];
    let e1 = v[t[1] as usize].sub(p0);
    let e2 = v[t[2] as usize].sub(p0);
    let p = ray.dir.cross(e2);
    let a = e1.dot(p);
    if a.abs() < 1e-5 {
        return false;
    }
    let f = 1.0 / a;
    let s = ray.origin.sub(p0);
    let u = f * s.dot(p);
    if !(0.0..=1.0).contains(&u) {
        return false;
    }
    let q = s.cross(e1);
    let w = f * ray.dir.dot(q);
    if w < 0.0 || u + w > 1.0 {
        return false;
    }
    let dist = f * e2.dot(q);
    if dist > 0.0 && dist < *distance {
        *distance = dist;
        return true;
    }
    false
}

/** @brief One group of a model: triangles under their own BIH. */
struct GroupModel {
    vertices: Vec<Vec3>,
    triangles: Vec<[u32; 3]>,
    tree: Bih,
}

impl GroupModel {
    /** @brief `GroupModel::readFromFile`; liquids are skipped (not needed for sight or height). */
    fn read(c: &mut Cursor) -> Option<Self> {
        c.aabox()?;
        c.u32()?;
        c.u32()?;
        c.tag(b"VERT")?;
        c.u32()?;
        let count = c.u32()? as usize;
        if count == 0 {
            return Some(Self {
                vertices: Vec::new(),
                triangles: Vec::new(),
                tree: Bih::default(),
            });
        }
        let vertices = (0..count).map(|_| c.vec3()).collect::<Option<Vec<_>>>()?;
        c.tag(b"TRIM")?;
        c.u32()?;
        let n = c.u32()? as usize;
        let triangles = (0..n)
            .map(|_| Some([c.u32()?, c.u32()?, c.u32()?]))
            .collect::<Option<Vec<_>>>()?;
        c.tag(b"MBIH")?;
        let tree = Bih::read(c)?;
        c.tag(b"LIQU")?;
        // The stored chunk size is not reliable; like WmoLiquid::readFromFile, read the fields themselves.
        if c.u32()? > 0 {
            let (tiles_x, tiles_y) = (c.u32()? as usize, c.u32()? as usize);
            c.vec3()?;
            c.u32()?;
            c.take((tiles_x + 1) * (tiles_y + 1) * 4)?;
            c.take(tiles_x * tiles_y)?;
        }
        Some(Self {
            vertices,
            triangles,
            tree,
        })
    }

    /** @brief `GroupModel::IntersectRay`: true once any triangle was hit. */
    fn intersect_ray(&self, ray: &Ray, distance: &mut f32, stop_at_first: bool) -> bool {
        if self.triangles.is_empty() {
            return false;
        }
        let mut hits = 0u32;
        self.tree
            .intersect_ray(ray, distance, stop_at_first, |r, entry, dist, _| {
                if intersect_triangle(self.triangles[entry as usize], &self.vertices, r, dist) {
                    hits += 1;
                }
                // The C++ callback reports "any hit so far", which also ends a stop-at-first search early.
                hits != 0
            });
        hits != 0
    }
}

/** @brief A model file (`.vmo`): groups under a BIH. */
pub struct WorldModel {
    groups: Vec<GroupModel>,
    tree: Bih,
}

impl WorldModel {
    /** @brief `WorldModel::readFile`. */
    fn read(bytes: &[u8]) -> Option<Self> {
        let mut c = Cursor {
            data: bytes,
            pos: 0,
        };
        c.tag(b"VMAP_6.0")?;
        c.tag(b"WMOD")?;
        c.u32()?;
        c.u32()?;
        let mut model = Self {
            groups: Vec::new(),
            tree: Bih::default(),
        };
        if c.tag(b"GMOD").is_some() {
            let count = c.u32()? as usize;
            for _ in 0..count {
                model.groups.push(GroupModel::read(&mut c)?);
            }
            c.tag(b"GBIH")?;
            model.tree = Bih::read(&mut c)?;
        }
        Some(model)
    }

    /** @brief `WorldModel::IntersectRay`. */
    fn intersect_ray(&self, ray: &Ray, distance: &mut f32, stop_at_first: bool) -> bool {
        if self.groups.len() == 1 {
            return self.groups[0].intersect_ray(ray, distance, stop_at_first);
        }
        let mut hit = false;
        self.tree
            .intersect_ray(ray, distance, stop_at_first, |r, entry, dist, stop| {
                if self.groups[entry as usize].intersect_ray(r, dist, stop) {
                    hit = true;
                }
                hit
            });
        hit
    }
}

/** @brief A placed model (`ModelSpawn` + `ModelInstance`). */
struct Instance {
    id: u32,
    flags: u32,
    pos: Vec3,
    bound: AaBox,
    scale: f32,
    inv_scale: f32,
    inv_rot: Mat3,
    model: Option<Arc<WorldModel>>,
}

impl Instance {
    /** @brief `ModelSpawn::readFromFile`; returns the spawn and its model name. */
    fn read(c: &mut Cursor) -> Option<(Self, String)> {
        let mut flags = c.u32()?;
        c.u16()?;
        let id = c.u32()?;
        let pos = c.vec3()?;
        let rot = c.vec3()?;
        let scale = c.f32()?;
        // G3D's default box is NaN: with it the "inside" test passes, so spawns without a bound always
        // reach the model check, as in C++.
        let nan = Vec3::new(f32::NAN, f32::NAN, f32::NAN);
        let bound = if flags & flag::HAS_BOUND != 0 {
            c.aabox()?
        } else {
            AaBox { lo: nan, hi: nan }
        };
        let len = c.u32()? as usize;
        if len > 500 {
            return None;
        }
        let name = String::from_utf8_lossy(c.take(len)?).into_owned();
        if NO_LOS_M2S.contains(&name.as_str()) {
            flags |= flag::NO_BREAK_LOS;
        }
        // G3D::pi() is 3.1415926535898 in double; the angle is formed in double and narrowed, as in C++.
        #[allow(clippy::approx_constant)] // G3D's own value of pi, not f64::consts::PI
        let angle = |deg: f32| (3.141_592_653_589_8f64 * f64::from(deg) / 180.0) as f32;
        let inv_rot = Mat3::from_euler_zyx(angle(rot.y), angle(rot.x), angle(rot.z)).inverse();
        Some((
            Self {
                id,
                flags,
                pos,
                bound,
                scale,
                inv_scale: 1.0 / scale,
                inv_rot,
                model: None,
            },
            name,
        ))
    }

    /** @brief `ModelInstance::intersectRay`. */
    fn intersect_ray(&self, ray: &Ray, max_dist: &mut f32, stop_at_first: bool) -> bool {
        let Some(model) = &self.model else {
            return false;
        };
        if !ray.meets(&self.bound) {
            return false;
        }
        let p = self
            .inv_rot
            .apply(ray.origin.sub(self.pos))
            .scale(self.inv_scale);
        let model_ray = Ray::new(p, self.inv_rot.apply(ray.dir));
        let mut distance = *max_dist * self.inv_scale;
        let hit = model.intersect_ray(&model_ray, &mut distance, stop_at_first);
        if hit {
            distance *= self.scale;
            *max_dist = distance;
        }
        hit
    }
}

/** @brief Collision geometry of one map (`StaticMapTree`). */
pub struct MapTree {
    map: u32,
    base: PathBuf,
    tiled: bool,
    tree: Bih,
    values: Vec<Option<Instance>>,
    models: HashMap<String, Option<Arc<WorldModel>>>,
}

impl MapTree {
    /** @brief Opens `MMM.vmtree`; `Ok(None)` when the map has no vmap data. */
    pub fn open(base: impl AsRef<Path>, map: u32) -> Result<Option<Self>, String> {
        let base = base.as_ref().to_path_buf();
        let bytes = match std::fs::read(base.join(format!("{map:03}.vmtree"))) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.to_string()),
        };
        let mut c = Cursor {
            data: &bytes,
            pos: 0,
        };
        let bad = || format!("bad vmtree for map {map}");
        c.tag(b"VMAP_6.0").ok_or_else(bad)?;
        let tiled = c.take(1).ok_or_else(bad)?[0] != 0;
        c.tag(b"NODE").ok_or_else(bad)?;
        let tree = Bih::read(&mut c).ok_or_else(bad)?;
        c.tag(b"GOBJ").ok_or_else(bad)?;
        let mut values: Vec<Option<Instance>> = (0..tree.objects.len()).map(|_| None).collect();
        let mut out = Self {
            map,
            base,
            tiled,
            tree,
            values: Vec::new(),
            models: HashMap::new(),
        };
        if !tiled && let Some((mut instance, name)) = Instance::read(&mut c) {
            instance.model = out.model(&name);
            if instance.model.is_none() {
                return Err(bad());
            }
            values[0] = Some(instance);
        }
        out.values = values;
        Ok(Some(out))
    }

    /** @brief Loads (once) and shares a model; the file is `<name>.vmo`, as in `acquireModelInstance`. */
    fn model(&mut self, name: &str) -> Option<Arc<WorldModel>> {
        let base = &self.base;
        self.models
            .entry(name.to_owned())
            .or_insert_with(|| {
                std::fs::read(base.join(format!("{name}.vmo")))
                    .ok()
                    .and_then(|b| WorldModel::read(&b))
                    .map(Arc::new)
            })
            .clone()
    }

    /** @brief `LoadMapTile`: adds the spawns of `MMM_XX_YY.vmtile`. Missing tiles are fine. */
    pub fn load_tile(&mut self, tile_x: u32, tile_y: u32) -> Result<(), String> {
        if !self.tiled {
            return Ok(());
        }
        let path = self
            .base
            .join(format!("{:03}_{tile_x:02}_{tile_y:02}.vmtile", self.map));
        let Ok(bytes) = std::fs::read(&path) else {
            return Ok(());
        };
        let mut c = Cursor {
            data: &bytes,
            pos: 0,
        };
        if c.tag(b"VMAP_6.0").is_none() {
            return Ok(());
        }
        let count = c.u32().unwrap_or(0);
        // Like C++, a broken spawn ends the tile but keeps the spawns read before it.
        for _ in 0..count {
            let Some((mut instance, name)) = Instance::read(&mut c) else {
                break;
            };
            instance.model = self.model(&name);
            let Some(referenced) = c.u32() else {
                break;
            };
            if let Some(slot) = self.values.get_mut(referenced as usize)
                && slot.is_none()
            {
                *slot = Some(instance);
            }
        }
        Ok(())
    }

    /** @brief Loads every tile of the map present on disk. */
    pub fn load_all_tiles(&mut self) -> Result<(), String> {
        for x in 0..64 {
            for y in 0..64 {
                self.load_tile(x, y)?;
            }
        }
        Ok(())
    }

    /** @brief World coordinates to the tree's (`convertPositionToInternalRep`). */
    fn internal(x: f32, y: f32, z: f32) -> Vec3 {
        let mid = 0.5f32 * 64.0 * 533.333_3;
        Vec3::new(mid - x, mid - y, z)
    }

    /** @brief `getIntersectionTime`: shortens max_dist to the first hit. */
    fn intersection(&self, ray: &Ray, max_dist: &mut f32, stop_at_first: bool, los: bool) -> bool {
        let mut distance = *max_dist;
        let mut hit = false;
        self.tree
            .intersect_ray(ray, &mut distance, stop_at_first, |r, entry, dist, stop| {
                let Some(Some(instance)) = self.values.get(entry as usize) else {
                    return false;
                };
                if los && instance.flags & flag::NO_BREAK_LOS != 0 {
                    return false;
                }
                let result = instance.intersect_ray(r, dist, stop);
                if result {
                    hit = true;
                }
                result
            });
        if hit {
            *max_dist = distance;
        }
        hit
    }

    /** @brief Line of sight between two world points (`VMapManager2::isInLineOfSight`). */
    pub fn in_line_of_sight(&self, a: (f32, f32, f32), b: (f32, f32, f32)) -> bool {
        let (p1, p2) = (Self::internal(a.0, a.1, a.2), Self::internal(b.0, b.1, b.2));
        if p1 == p2 {
            return true;
        }
        let mut max_dist = p2.sub(p1).magnitude();
        if max_dist < 1e-10 {
            return true;
        }
        let ray = Ray::new(p1, p2.sub(p1).div(max_dist));
        !self.intersection(&ray, &mut max_dist, true, true)
    }

    /** @brief Highest model surface below a point within a search distance (`VMapManager2::getHeight`). */
    pub fn height(&self, x: f32, y: f32, z: f32, max_search: f32) -> f32 {
        let p = Self::internal(x, y, z);
        let ray = Ray::new(p, Vec3::new(0.0, 0.0, -1.0));
        let mut max_dist = max_search;
        if self.intersection(&ray, &mut max_dist, false, false) {
            let h = p.z - max_dist;
            if h < f32::INFINITY {
                return h;
            }
        }
        INVALID_HEIGHT_VALUE
    }

    /** @brief World-space bounds of the loaded spawns that carry one (buildings, caves), sorted for stability. */
    pub fn spawn_bounds(&self) -> Vec<(Point, Point)> {
        let mid = 0.5f32 * 64.0 * 533.333_3;
        let mut out: Vec<_> = self
            .values
            .iter()
            .flatten()
            .filter(|i| i.flags & flag::HAS_BOUND != 0)
            .map(|i| {
                // internal x/y run opposite to world x/y, so the corners swap
                (
                    (mid - i.bound.hi.x, mid - i.bound.hi.y, i.bound.lo.z),
                    (mid - i.bound.lo.x, mid - i.bound.lo.y, i.bound.hi.z),
                )
            })
            .collect();
        out.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        out
    }

    /** @brief Names of models that failed to parse, for diagnostics. */
    pub fn failed_models(&self) -> Vec<String> {
        self.models
            .iter()
            .filter(|(_, m)| m.is_none())
            .map(|(n, _)| n.clone())
            .collect()
    }

    /** @brief Models read so far: (parsed, failed). */
    pub fn model_stats(&self) -> (usize, usize) {
        let ok = self.models.values().filter(|m| m.is_some()).count();
        (ok, self.models.len() - ok)
    }

    /** @brief Number of spawn slots filled by the loaded tiles. */
    pub fn loaded_spawns(&self) -> usize {
        self.values.iter().filter(|v| v.is_some()).count()
    }

    /** @brief Model ids of loaded spawns, for diagnostics. */
    pub fn spawn_ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.values.iter().flatten().map(|i| i.id)
    }

    /** @brief Visits spawns whose bounds contain a point (area lookup comes in a later step). */
    pub fn spawns_at(&self, x: f32, y: f32, z: f32) -> Vec<u32> {
        let mut out = Vec::new();
        self.tree
            .intersect_point(Self::internal(x, y, z), |_, entry| {
                if let Some(Some(i)) = self.values.get(entry as usize) {
                    out.push(i.id);
                }
            });
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /** @brief Rotations built from Euler angles invert back to the identity. */
    fn rotation_inverse() {
        let m = Mat3::from_euler_zyx(0.3, -1.1, 2.0);
        let p = m.mul(&m.inverse());
        for (i, row) in p.0.iter().enumerate() {
            for (j, v) in row.iter().enumerate() {
                assert!((v - f32::from(u8::from(i == j))).abs() < 1e-5);
            }
        }
    }

    #[test]
    /** @brief A ray hits a triangle in front of it and misses one behind it. */
    fn triangle() {
        let v = [
            Vec3::new(0.0, -1.0, -1.0),
            Vec3::new(0.0, 1.0, -1.0),
            Vec3::new(0.0, 0.0, 1.0),
        ];
        let mut d = 100.0;
        assert!(intersect_triangle(
            [0, 1, 2],
            &v,
            &Ray::new(Vec3::new(-5.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)),
            &mut d
        ));
        assert!((d - 5.0).abs() < 1e-6);
        let mut d = 100.0;
        assert!(!intersect_triangle(
            [0, 1, 2],
            &v,
            &Ray::new(Vec3::new(5.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)),
            &mut d
        ));
    }
}

/** @brief A world-space point (x, y, z). */
pub type Point = (f32, f32, f32);

/** @brief One parity query: a sight line between two points and a height probe below the first. */
#[derive(Clone, Copy, Debug)]
pub struct ParityQuery {
    pub map: u32,
    pub a: (f32, f32, f32),
    pub b: (f32, f32, f32),
    pub probe_z: f32,
    pub probe_dist: f32,
}

/**
 * @brief Seeded queries near the ground: eye-level points on real terrain up to 80 yards apart, so sight
 * lines cross trees, rocks and buildings. Shared by the parity test and the generator binary.
 */
pub fn parity_queries(maps_dir: &Path, map: u32, count: usize, seed: u64) -> Vec<ParityQuery> {
    use crate::terrain::{GridMap, SIZE_OF_GRIDS, tile_file};
    let mut state = seed;
    let mut next = move || {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    };
    let unit = |v: u64| (v >> 40) as f32 / (1u32 << 24) as f32;
    let mut tiles = Vec::new();
    for gx in 0..64 {
        for gy in 0..64 {
            if let Ok(Some(t)) = GridMap::open(maps_dir.join(tile_file(map, gx, gy))) {
                tiles.push((gx, gy, t));
            }
        }
    }
    let mut out = Vec::with_capacity(count);
    while out.len() < count && !tiles.is_empty() {
        let (gx, gy, tile) = &tiles[(next() % tiles.len() as u64) as usize];
        let x = (32.0 - *gx as f32 - unit(next())) * SIZE_OF_GRIDS;
        let y = (32.0 - *gy as f32 - unit(next())) * SIZE_OF_GRIDS;
        let z = tile.height(x, y) + 0.5 + 2.5 * unit(next());
        let angle = unit(next()) * std::f32::consts::TAU;
        let dist = 5.0 + 75.0 * unit(next());
        let (x2, y2) = (x + angle.cos() * dist, y + angle.sin() * dist);
        // the far end uses the same tile's surface; off-tile it is still a valid sight line
        let z2 = tile.height(x2, y2).max(z - 30.0) + 0.5 + 2.5 * unit(next());
        if !(z.is_finite() && z2.is_finite() && z > -10_000.0) {
            continue;
        }
        out.push(ParityQuery {
            map,
            a: (x, y, z),
            b: (x2, y2, z2),
            probe_z: z + 20.0,
            probe_dist: 50.0,
        });
    }
    out
}

/** @brief Seeded queries inside and around building bounds: walls, floors and interiors. */
pub fn parity_queries_in_models(
    tree: &MapTree,
    map: u32,
    count: usize,
    seed: u64,
) -> Vec<ParityQuery> {
    let bounds = tree.spawn_bounds();
    let mut state = seed;
    let mut next = move || {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    };
    let unit = |v: u64| (v >> 40) as f32 / (1u32 << 24) as f32;
    let mut out = Vec::with_capacity(count);
    while out.len() < count && !bounds.is_empty() {
        let (lo, hi) = bounds[(next() % bounds.len() as u64) as usize];
        let mut point = || {
            (
                lo.0 + (hi.0 - lo.0) * unit(next()),
                lo.1 + (hi.1 - lo.1) * unit(next()),
                lo.2 + (hi.2 - lo.2) * unit(next()),
            )
        };
        let (a, b) = (point(), point());
        if !(a.0.is_finite()
            && a.1.is_finite()
            && a.2.is_finite()
            && b.0.is_finite()
            && b.1.is_finite()
            && b.2.is_finite())
        {
            continue;
        }
        out.push(ParityQuery {
            map,
            a,
            b,
            probe_z: a.2,
            probe_dist: 100.0,
        });
    }
    out
}
