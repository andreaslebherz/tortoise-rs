/*!
 * @brief Safe wrapper over Detour, the navigation-mesh library of the C++ server (vendored vMaNGOS copy).
 *
 * Detour works in its own axis order: (wow y, wow z, wow x). The wrapper takes Detour coordinates; the
 * caller converts.
 */

use std::ffi::{c_int, c_uchar, c_ulonglong, c_ushort};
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

impl Drop for NavQuery<'_> {
    /** @brief Frees the query. */
    fn drop(&mut self) {
        // SAFETY: created by tw_dt_query_new, freed once.
        unsafe { tw_dt_query_free(self.raw.as_ptr()) }
    }
}
