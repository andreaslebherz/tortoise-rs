/*!
 * @brief Safe wrapper over Detour, the navigation-mesh library of the C++ server (vendored vMaNGOS copy).
 *
 * Detour works in its own axis order: (wow y, wow z, wow x). The wrapper takes Detour coordinates; the
 * caller converts.
 */

use std::ffi::{c_int, c_uchar, c_uint, c_ulonglong, c_ushort};
use std::ptr::NonNull;

#[repr(C)]
struct RawMesh {
    _private: [u8; 0],
}

#[repr(C)]
struct RawQuery {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn tw_dt_navmesh_new(params: *const c_uchar, size: c_int) -> *mut RawMesh;
    fn tw_dt_navmesh_free(mesh: *mut RawMesh);
    fn tw_dt_navmesh_add_tile(mesh: *mut RawMesh, data: *const c_uchar, size: c_int)
    -> c_ulonglong;
    fn tw_dt_query_new(mesh: *const RawMesh, max_nodes: c_int) -> *mut RawQuery;
    fn tw_dt_query_free(q: *mut RawQuery);
    fn tw_dt_nearest_poly(
        q: *const RawQuery,
        center: *const f32,
        extents: *const f32,
        include: c_ushort,
        exclude: c_ushort,
        nearest: *mut f32,
    ) -> c_ulonglong;
    fn tw_dt_path(
        q: *const RawQuery,
        start_ref: c_ulonglong,
        end_ref: c_ulonglong,
        start: *const f32,
        end: *const f32,
        include: c_ushort,
        exclude: c_ushort,
        points: *mut f32,
        max_points: c_int,
    ) -> c_int;
    fn tw_dt_find_nearest_poly(
        q: *const RawQuery,
        center: *const f32,
        extents: *const f32,
        include: c_ushort,
        exclude: c_ushort,
        r: *mut c_ulonglong,
        nearest: *mut f32,
    ) -> c_uint;
    fn tw_dt_find_path(
        q: *const RawQuery,
        start_ref: c_ulonglong,
        end_ref: c_ulonglong,
        start: *const f32,
        end: *const f32,
        include: c_ushort,
        exclude: c_ushort,
        path: *mut c_ulonglong,
        count: *mut c_int,
        max_path: c_int,
    ) -> c_uint;
    fn tw_dt_find_straight_path(
        q: *const RawQuery,
        start: *const f32,
        end: *const f32,
        path: *const c_ulonglong,
        path_size: c_int,
        points: *mut f32,
        flags: *mut c_uchar,
        refs: *mut c_ulonglong,
        count: *mut c_int,
        max_points: c_int,
        options: c_int,
    ) -> c_uint;
    fn tw_dt_closest_point_on_poly(
        q: *const RawQuery,
        r: c_ulonglong,
        pos: *const f32,
        closest: *mut f32,
        over: *mut c_int,
    ) -> c_uint;
    fn tw_dt_closest_point_on_poly_boundary(
        q: *const RawQuery,
        r: c_ulonglong,
        pos: *const f32,
        closest: *mut f32,
    ) -> c_uint;
    fn tw_dt_move_along_surface(
        q: *const RawQuery,
        start_ref: c_ulonglong,
        start: *const f32,
        end: *const f32,
        include: c_ushort,
        exclude: c_ushort,
        result: *mut f32,
        visited: *mut c_ulonglong,
        visited_count: *mut c_int,
        max_visited: c_int,
    ) -> c_uint;
    fn tw_dt_poly_height(
        q: *const RawQuery,
        r: c_ulonglong,
        pos: *const f32,
        height: *mut f32,
    ) -> c_uint;
    fn tw_dt_raycast(
        q: *const RawQuery,
        start_ref: c_ulonglong,
        start: *const f32,
        end: *const f32,
        include: c_ushort,
        exclude: c_ushort,
        t: *mut f32,
        normal: *mut f32,
        path: *mut c_ulonglong,
        path_count: *mut c_int,
        max_path: c_int,
    ) -> c_uint;
    fn tw_dt_random_point_around_circle(
        q: *const RawQuery,
        start_ref: c_ulonglong,
        center: *const f32,
        radius: f32,
        include: c_ushort,
        exclude: c_ushort,
        frand: extern "C" fn() -> f32,
        out_ref: *mut c_ulonglong,
        out_pt: *mut f32,
    ) -> c_uint;
    fn tw_dt_poly_neighbours(
        mesh: *const RawMesh,
        r: c_ulonglong,
        out: *mut c_ulonglong,
        max: c_int,
    ) -> c_int;
    fn tw_dt_offmesh_endpoints(
        mesh: *const RawMesh,
        prev: c_ulonglong,
        r: c_ulonglong,
        start: *mut f32,
        end: *mut f32,
    ) -> c_uint;
    fn tw_dt_have_tile(mesh: *const RawMesh, pos: *const f32) -> c_int;
}

/** @brief Detour status word (DT_FAILURE, DT_SUCCESS and detail bits). */
pub type Status = u32;

/** @brief DT_FAILURE bit. */
pub const DT_FAILURE: Status = 1 << 31;
/** @brief DT_SUCCESS bit. */
pub const DT_SUCCESS: Status = 1 << 30;
/** @brief Straight path vertex flag: end of path. */
pub const DT_STRAIGHTPATH_END: u8 = 0x02;
/** @brief Straight path vertex flag: start of an off-mesh connection. */
pub const DT_STRAIGHTPATH_OFFMESH_CONNECTION: u8 = 0x04;
/** @brief Straight path option: a vertex at every polygon edge crossing. */
pub const DT_STRAIGHTPATH_ALL_CROSSINGS: i32 = 0x02;

/** @brief dtStatusFailed. */
pub fn failed(s: Status) -> bool {
    s & DT_FAILURE != 0
}

/** @brief Include/exclude polygon flags of a dtQueryFilter (area costs at the default 1.0). */
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    /** @brief Flags a polygon needs one of. */
    pub include: u16,
    /** @brief Flags a polygon must not have. */
    pub exclude: u16,
}

/** @brief One result of findStraightPath. */
#[derive(Clone, Copy, Debug)]
pub struct StraightPoint {
    /** @brief Detour position. */
    pub pos: [f32; 3],
    /** @brief DT_STRAIGHTPATH_* flags. */
    pub flags: u8,
    /** @brief The polygon entered at this vertex. */
    pub poly: u64,
}

/** @brief A navigation mesh; owns its tiles. */
pub struct NavMesh(NonNull<RawMesh>);

// Detour meshes are read-only after loading; queries hold their own scratch state.
unsafe impl Send for NavMesh {}
unsafe impl Sync for NavMesh {}

impl NavMesh {
    /** @brief Creates a mesh from the 28-byte parameter block of a `.mmap` file. */
    pub fn new(params: &[u8]) -> Option<Self> {
        let len = c_int::try_from(params.len()).ok()?;
        // SAFETY: the shim copies `len` bytes and checks the size.
        NonNull::new(unsafe { tw_dt_navmesh_new(params.as_ptr(), len) }).map(Self)
    }

    /** @brief Adds a tile from the bytes after the `.mmtile` header; false when Detour refuses it. */
    pub fn add_tile(&mut self, data: &[u8]) -> bool {
        let Ok(len) = c_int::try_from(data.len()) else {
            return false;
        };
        // SAFETY: the shim copies the bytes into Detour-owned memory.
        unsafe { tw_dt_navmesh_add_tile(self.0.as_ptr(), data.as_ptr(), len) != 0 }
    }

    /** @brief Whether the tile under a Detour point is loaded (`PathInfo::HaveTiles`). */
    pub fn have_tile(&self, pos: [f32; 3]) -> bool {
        // SAFETY: pos is a 3-float array.
        unsafe { tw_dt_have_tile(self.0.as_ptr(), pos.as_ptr()) != 0 }
    }

    /** @brief Linked neighbour polygons in link order, at most `max`; `None` for a bad ref. */
    pub fn neighbours(&self, poly: u64, max: usize) -> Option<Vec<u64>> {
        let mut out = vec![0u64; max];
        // SAFETY: out holds `max` refs.
        let n = unsafe {
            tw_dt_poly_neighbours(
                self.0.as_ptr(),
                poly,
                out.as_mut_ptr(),
                c_int::try_from(max).ok()?,
            )
        };
        out.truncate(usize::try_from(n).ok()?);
        Some(out)
    }

    /** @brief Start and end points of an off-mesh connection polygon entered from `prev`. */
    pub fn offmesh_endpoints(&self, prev: u64, poly: u64) -> Result<([f32; 3], [f32; 3]), Status> {
        let (mut a, mut b) = ([0f32; 3], [0f32; 3]);
        // SAFETY: a and b are 3-float arrays.
        let s = unsafe {
            tw_dt_offmesh_endpoints(self.0.as_ptr(), prev, poly, a.as_mut_ptr(), b.as_mut_ptr())
        };
        if failed(s) { Err(s) } else { Ok((a, b)) }
    }
}

impl Drop for NavMesh {
    /** @brief Frees the mesh and its tiles. */
    fn drop(&mut self) {
        // SAFETY: created by tw_dt_navmesh_new, freed once.
        unsafe { tw_dt_navmesh_free(self.0.as_ptr()) }
    }
}

/** @brief A path query bound to a mesh (one per thread, as `MMapManager::GetNavMeshQuery`). */
pub struct NavQuery<'m> {
    raw: NonNull<RawQuery>,
    _mesh: &'m NavMesh,
}

impl<'m> NavQuery<'m> {
    /** @brief New query with a node pool of `max_nodes`. */
    pub fn new(mesh: &'m NavMesh, max_nodes: i32) -> Option<Self> {
        // SAFETY: the mesh outlives the query (lifetime 'm).
        NonNull::new(unsafe { tw_dt_query_new(mesh.0.as_ptr(), max_nodes) })
            .map(|raw| Self { raw, _mesh: mesh })
    }

    /** @brief Nearest polygon to a point within the search extents: (poly ref, nearest point). */
    pub fn nearest_poly(
        &self,
        center: [f32; 3],
        extents: [f32; 3],
        include: u16,
        exclude: u16,
    ) -> Option<(u64, [f32; 3])> {
        let mut nearest = [0f32; 3];
        // SAFETY: all pointers reference 3-float arrays that live for the call.
        let r = unsafe {
            tw_dt_nearest_poly(
                self.raw.as_ptr(),
                center.as_ptr(),
                extents.as_ptr(),
                include,
                exclude,
                nearest.as_mut_ptr(),
            )
        };
        (r != 0).then_some((r, nearest))
    }

    /** @brief Straight path between two points on known polygons, up to `max_points` corners. */
    pub fn path(
        &self,
        start: (u64, [f32; 3]),
        end: (u64, [f32; 3]),
        include: u16,
        exclude: u16,
        max_points: usize,
    ) -> Option<Vec<[f32; 3]>> {
        let mut points = vec![0f32; max_points * 3];
        let max = c_int::try_from(max_points).ok()?;
        // SAFETY: `points` holds max_points * 3 floats; start/end are 3-float arrays.
        let n = unsafe {
            tw_dt_path(
                self.raw.as_ptr(),
                start.0,
                end.0,
                start.1.as_ptr(),
                end.1.as_ptr(),
                include,
                exclude,
                points.as_mut_ptr(),
                max,
            )
        };
        let n = usize::try_from(n).ok()?;
        Some(
            points[..n * 3]
                .chunks(3)
                .map(|c| [c[0], c[1], c[2]])
                .collect(),
        )
    }
}

impl NavQuery<'_> {
    /** @brief The mesh this query reads. */
    pub fn mesh(&self) -> &NavMesh {
        self._mesh
    }

    /** @brief findNearestPoly with status: (ref, nearest point); ref 0 when nothing is in the extents. */
    pub fn find_nearest_poly(
        &self,
        center: [f32; 3],
        extents: [f32; 3],
        filter: Filter,
    ) -> Result<(u64, [f32; 3]), Status> {
        let mut r = 0u64;
        let mut nearest = [0f32; 3];
        // SAFETY: 3-float arrays and one ref out.
        let s = unsafe {
            tw_dt_find_nearest_poly(
                self.raw.as_ptr(),
                center.as_ptr(),
                extents.as_ptr(),
                filter.include,
                filter.exclude,
                &mut r,
                nearest.as_mut_ptr(),
            )
        };
        if failed(s) { Err(s) } else { Ok((r, nearest)) }
    }

    /** @brief findPath: the polygon corridor (status kept, it may be partial), at most `max` polys. */
    pub fn find_path(
        &self,
        start_ref: u64,
        end_ref: u64,
        start: [f32; 3],
        end: [f32; 3],
        filter: Filter,
        max: usize,
    ) -> (Status, Vec<u64>) {
        let mut path = vec![0u64; max];
        let mut n: c_int = 0;
        // SAFETY: path holds `max` refs.
        let s = unsafe {
            tw_dt_find_path(
                self.raw.as_ptr(),
                start_ref,
                end_ref,
                start.as_ptr(),
                end.as_ptr(),
                filter.include,
                filter.exclude,
                path.as_mut_ptr(),
                &mut n,
                max as c_int,
            )
        };
        path.truncate(usize::try_from(n).unwrap_or(0));
        (s, path)
    }

    /** @brief findStraightPath over a corridor, at most `max` points. */
    pub fn find_straight_path(
        &self,
        start: [f32; 3],
        end: [f32; 3],
        path: &[u64],
        max: usize,
        options: i32,
    ) -> (Status, Vec<StraightPoint>) {
        let mut pts = vec![0f32; max * 3];
        let mut flags = vec![0u8; max];
        let mut refs = vec![0u64; max];
        let mut n: c_int = 0;
        // SAFETY: outputs hold `max` entries; path is a live slice.
        let s = unsafe {
            tw_dt_find_straight_path(
                self.raw.as_ptr(),
                start.as_ptr(),
                end.as_ptr(),
                path.as_ptr(),
                path.len() as c_int,
                pts.as_mut_ptr(),
                flags.as_mut_ptr(),
                refs.as_mut_ptr(),
                &mut n,
                max as c_int,
                options,
            )
        };
        let n = usize::try_from(n).unwrap_or(0).min(max);
        let out = (0..n)
            .map(|i| StraightPoint {
                pos: [pts[i * 3], pts[i * 3 + 1], pts[i * 3 + 2]],
                flags: flags[i],
                poly: refs[i],
            })
            .collect();
        (s, out)
    }

    /** @brief closestPointOnPoly: (point, position over the polygon). */
    pub fn closest_point_on_poly(
        &self,
        poly: u64,
        pos: [f32; 3],
    ) -> Result<([f32; 3], bool), Status> {
        let mut out = [0f32; 3];
        let mut over: c_int = 0;
        // SAFETY: 3-float arrays.
        let s = unsafe {
            tw_dt_closest_point_on_poly(
                self.raw.as_ptr(),
                poly,
                pos.as_ptr(),
                out.as_mut_ptr(),
                &mut over,
            )
        };
        if failed(s) {
            Err(s)
        } else {
            Ok((out, over != 0))
        }
    }

    /** @brief closestPointOnPolyBoundary. */
    pub fn closest_point_on_poly_boundary(
        &self,
        poly: u64,
        pos: [f32; 3],
    ) -> Result<[f32; 3], Status> {
        let mut out = [0f32; 3];
        // SAFETY: 3-float arrays.
        let s = unsafe {
            tw_dt_closest_point_on_poly_boundary(
                self.raw.as_ptr(),
                poly,
                pos.as_ptr(),
                out.as_mut_ptr(),
            )
        };
        if failed(s) { Err(s) } else { Ok(out) }
    }

    /** @brief moveAlongSurface: (result position, visited polygons), at most `max` visited. */
    pub fn move_along_surface(
        &self,
        start_ref: u64,
        start: [f32; 3],
        end: [f32; 3],
        filter: Filter,
        max: usize,
    ) -> Result<([f32; 3], Vec<u64>), Status> {
        let mut out = [0f32; 3];
        let mut visited = vec![0u64; max];
        let mut n: c_int = 0;
        // SAFETY: visited holds `max` refs.
        let s = unsafe {
            tw_dt_move_along_surface(
                self.raw.as_ptr(),
                start_ref,
                start.as_ptr(),
                end.as_ptr(),
                filter.include,
                filter.exclude,
                out.as_mut_ptr(),
                visited.as_mut_ptr(),
                &mut n,
                max as c_int,
            )
        };
        if failed(s) {
            return Err(s);
        }
        visited.truncate(usize::try_from(n).unwrap_or(0));
        Ok((out, visited))
    }

    /** @brief getPolyHeight. */
    pub fn poly_height(&self, poly: u64, pos: [f32; 3]) -> Result<f32, Status> {
        let mut h = 0f32;
        // SAFETY: pos is a 3-float array.
        let s = unsafe { tw_dt_poly_height(self.raw.as_ptr(), poly, pos.as_ptr(), &mut h) };
        if failed(s) { Err(s) } else { Ok(h) }
    }

    /** @brief raycast: (t, hit normal, visited polygons), at most `max` visited. */
    pub fn raycast(
        &self,
        start_ref: u64,
        start: [f32; 3],
        end: [f32; 3],
        filter: Filter,
        max: usize,
    ) -> Result<(f32, [f32; 3], Vec<u64>), Status> {
        let mut t = 0f32;
        let mut normal = [0f32; 3];
        let mut path = vec![0u64; max];
        let mut n: c_int = 0;
        // SAFETY: path holds `max` refs.
        let s = unsafe {
            tw_dt_raycast(
                self.raw.as_ptr(),
                start_ref,
                start.as_ptr(),
                end.as_ptr(),
                filter.include,
                filter.exclude,
                &mut t,
                normal.as_mut_ptr(),
                path.as_mut_ptr(),
                &mut n,
                max as c_int,
            )
        };
        if failed(s) {
            return Err(s);
        }
        path.truncate(usize::try_from(n).unwrap_or(0));
        Ok((t, normal, path))
    }

    /** @brief findRandomPointAroundCircle: (polygon, point); `frand` gives the random numbers in [0, 1). */
    pub fn random_point_around_circle(
        &self,
        start_ref: u64,
        center: [f32; 3],
        radius: f32,
        filter: Filter,
        frand: &mut dyn FnMut() -> f32,
    ) -> Result<(u64, [f32; 3]), Status> {
        let mut r: c_ulonglong = 0;
        let mut out = [0f32; 3];
        let ptr: *mut (dyn FnMut() -> f32 + '_) = frand;
        // SAFETY: the pointer is only read by the trampoline during this call, while `frand` is borrowed.
        let ptr: *mut (dyn FnMut() -> f32 + 'static) = unsafe { std::mem::transmute(ptr) };
        FRAND.with(|f| f.set(Some(ptr)));
        // SAFETY: center and out are 3-float arrays.
        let s = unsafe {
            tw_dt_random_point_around_circle(
                self.raw.as_ptr(),
                start_ref,
                center.as_ptr(),
                radius,
                filter.include,
                filter.exclude,
                frand_trampoline,
                &mut r,
                out.as_mut_ptr(),
            )
        };
        FRAND.with(|f| f.set(None));
        if failed(s) { Err(s) } else { Ok((r, out)) }
    }
}

impl Drop for NavQuery<'_> {
    /** @brief Frees the query. */
    fn drop(&mut self) {
        // SAFETY: created by tw_dt_query_new, freed once.
        unsafe { tw_dt_query_free(self.raw.as_ptr()) }
    }
}

thread_local! {
    /** @brief The random source of the running `random_point_around_circle` call (Detour takes a bare function). */
    static FRAND: std::cell::Cell<Option<*mut (dyn FnMut() -> f32 + 'static)>> = const { std::cell::Cell::new(None) };
}

/** @brief Detour's `frand`: the caller's random source, or 0.5 outside a call. */
extern "C" fn frand_trampoline() -> f32 {
    FRAND.with(|f| match f.get() {
        // SAFETY: set only for the duration of the call that owns the closure.
        Some(p) => unsafe { (*p)() },
        None => 0.5,
    })
}
