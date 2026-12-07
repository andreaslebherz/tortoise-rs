/*!
 * @brief Path finding over the navigation mesh, a port of `PathInfo` (Maps/PathFinder.cpp): polygon corridor,
 * smooth point path in 2 yard steps, shortcuts, incomplete and forced paths.
 */

use detour_sys::{
    DT_STRAIGHTPATH_END, DT_STRAIGHTPATH_OFFMESH_CONNECTION, Filter, NavQuery, Status, failed,
};

/** @brief World point (x, y, z). */
pub type Point = [f32; 3];

/** @brief World point to Detour order (y, z, x). */
fn to_detour(p: Point) -> [f32; 3] {
    [p[1], p[2], p[0]]
}

/** @brief Detour point back to world order. */
fn from_detour(p: [f32; 3]) -> Point {
    [p[2], p[0], p[1]]
}

/** @brief Most polygons in a corridor. */
pub const MAX_PATH_LENGTH: usize = 256;
/** @brief Most points in a point path. */
pub const MAX_POINT_PATH_LENGTH: usize = 256;
/** @brief Distance to the steer target that counts as arrived. */
const SMOOTH_PATH_SLOP: f32 = 0.4;
/** @brief Distance between smooth path steps. */
const SMOOTH_PATH_STEP_SIZE: f32 = 2.0;

/** @brief Navmesh polygon flags (`NavTerrain`). */
pub mod nav {
    /** @brief Walkable ground. */
    pub const GROUND: u16 = 0x01;
    /** @brief Lava. */
    pub const MAGMA: u16 = 0x02;
    /** @brief Slime. */
    pub const SLIME: u16 = 0x04;
    /** @brief Water. */
    pub const WATER: u16 = 0x08;
    /** @brief Slopes above the player climb angle. */
    pub const STEEP_SLOPES: u16 = 0x10;
}

/** @brief `PathType` bits. */
pub mod path_type {
    /** @brief Path not built yet. */
    pub const BLANK: u32 = 0x0000;
    /** @brief Normal path. */
    pub const NORMAL: u32 = 0x0001;
    /** @brief Straight line through obstacles. */
    pub const SHORTCUT: u32 = 0x0002;
    /** @brief Partial path that gets closer. */
    pub const INCOMPLETE: u32 = 0x0004;
    /** @brief No valid path. */
    pub const NOPATH: u32 = 0x0008;
    /** @brief Flying, swimming or a map without navmesh. */
    pub const NOT_USING_PATH: u32 = 0x0010;
    /** @brief Destination forced. */
    pub const DEST_FORCED: u32 = 0x0020;
    /** @brief Flight path. */
    pub const FLYPATH: u32 = 0x0040;
    /** @brief Underwater path. */
    pub const UNDERWATER: u32 = 0x0080;
    /** @brief Caster already in range. */
    pub const CASTER: u32 = 0x0100;
}

/** @brief Movement abilities of the unit that moves. */
#[derive(Clone, Copy, Debug)]
pub struct Mover {
    /** @brief `CanWalk`. */
    pub can_walk: bool,
    /** @brief `CanSwim`. */
    pub can_swim: bool,
    /** @brief `CanFly`. */
    pub can_fly: bool,
    /** @brief Player (water only, no magma and slime). */
    pub is_player: bool,
    /** @brief UNIT_STAT_IGNORE_PATHFINDING. */
    pub ignore_pathfinding: bool,
}

/** @brief World queries the path finder needs besides the navmesh. */
pub trait PathEnv {
    /** @brief `TerrainInfo::IsSwimmable`. */
    fn is_swimmable(&self, p: Point) -> bool;
    /** @brief `Map::FindCollisionModel` between two points. */
    fn collides(&self, a: Point, b: Point) -> bool;
    /** @brief Liquid level at a point, `None` without water (`getLiquidStatus` == NO_WATER). */
    fn liquid_level(&self, p: Point) -> Option<f32>;
    /** @brief `UpdateGroundPositionZ`. */
    fn ground_z(&self, p: Point) -> f32;
    /** @brief The mover stands in one of the `NoMovementAreas` (Tel'Abim shores). */
    fn in_no_movement_area(&self) -> bool;
}

/** @brief A path from the mover's position to a destination. */
pub struct PathInfo {
    polys: Vec<u64>,
    points: Vec<Point>,
    kind: u32,
    use_straight_path: bool,
    force_destination: bool,
    point_path_limit: usize,
    start: Point,
    end: Point,
    actual_end: Point,
    mover: Mover,
    filter: Filter,
    target_allowed_flags: u16,
}

/** @brief `Vector3::squaredLength` of a - b. */
fn dist_sqr(a: Point, b: Point) -> f32 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
}

/** @brief `PathInfo::inRange`: within r in the plane and h in height. */
fn in_range(p1: Point, p2: Point, r: f32, h: f32) -> bool {
    let d = [p1[0] - p2[0], p1[1] - p2[1], p1[2] - p2[2]];
    d[0] * d[0] + d[1] * d[1] < r * r && d[2].abs() < h
}

/** @brief `PathInfo::inRangeYZX` on Detour points. */
fn in_range_yzx(v1: [f32; 3], v2: [f32; 3], r: f32, h: f32) -> bool {
    let dx = v2[0] - v1[0];
    let dy = v2[1] - v1[1];
    let dz = v2[2] - v1[2];
    dx * dx + dz * dz < r * r && dy.abs() < h
}

/** @brief `dtVdist`. */
fn vdist(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

/** @brief `PathInfo::FindWalkPoly`: nearest polygon not more than 3 yards above the point; 0 when none. */
pub fn find_walk_poly(
    query: &NavQuery,
    point: [f32; 3],
    filter: Filter,
    z_search: f32,
) -> (u64, [f32; 3]) {
    match query.find_nearest_poly(point, [5.0, z_search, 5.0], filter) {
        Ok((r, closest)) if closest[1] <= point[1] + 3.0 => (r, closest),
        Ok((_, closest)) => (0, closest),
        Err(_) => (0, [0.0; 3]),
    }
}

/** @brief `PathInfo::fixupCorridor`: splices the polygons visited by a move into the corridor. */
fn fixup_corridor(path: &mut Vec<u64>, max_path: usize, visited: &[u64]) {
    let mut furthest: Option<(usize, usize)> = None;
    'outer: for i in (0..path.len()).rev() {
        let mut found = None;
        for j in (0..visited.len()).rev() {
            if path[i] == visited[j] {
                found = Some(j);
            }
        }
        if let Some(j) = found {
            furthest = Some((i, j));
            break 'outer;
        }
    }
    let Some((fp, fv)) = furthest else { return };
    let npath = path.len();
    let req = visited.len() - fv;
    let orig = (fp + 1).min(npath);
    let mut size = npath.saturating_sub(orig);
    if req + size > max_path {
        size = max_path - req;
    }
    let mut out: Vec<u64> = (0..req).map(|i| visited[visited.len() - 1 - i]).collect();
    out.extend_from_slice(&path[orig..orig + size]);
    *path = out;
}

/** @brief `fixupShortcuts`: cuts the corridor to a neighbour of its first polygon within the next 6. */
fn fixup_shortcuts(path: &mut Vec<u64>, query: &NavQuery) {
    let npath = path.len();
    if npath < 3 {
        return;
    }
    let Some(neis) = query.mesh().neighbours(path[0], 16) else {
        return;
    };
    let mut cut = 0;
    let mut i = 6.min(npath) as isize - 1;
    while i > 1 && cut == 0 {
        if neis.contains(&path[i as usize]) {
            cut = i as usize;
        }
        i -= 1;
    }
    if cut > 1 {
        let offset = cut - 1;
        path.drain(1..1 + offset);
    }
}

impl PathInfo {
    /** @brief New path for a mover (`PathInfo::PathInfo` + `createFilter`). */
    pub fn new(mover: Mover) -> Self {
        let mut include = 0;
        if mover.can_walk {
            include |= nav::GROUND;
        }
        if mover.can_swim {
            // Creatures take no environmental damage, so lava and slime are fine for them.
            include |= if mover.is_player {
                nav::WATER
            } else {
                nav::WATER | nav::MAGMA | nav::SLIME
            };
        }
        Self {
            polys: Vec::new(),
            points: Vec::new(),
            kind: path_type::BLANK,
            use_straight_path: false,
            force_destination: false,
            point_path_limit: MAX_POINT_PATH_LENGTH,
            start: [0.0; 3],
            end: [0.0; 3],
            actual_end: [0.0; 3],
            mover,
            filter: Filter {
                include,
                exclude: 0,
            },
            target_allowed_flags: 0,
        }
    }

    /** @brief `setUseStrightPath`. */
    pub fn set_use_straight_path(&mut self, on: bool) {
        self.use_straight_path = on;
    }

    /** @brief `setPathLengthLimit`. */
    pub fn set_path_length_limit(&mut self, dist: f32) {
        self.point_path_limit = MAX_POINT_PATH_LENGTH.min((dist / SMOOTH_PATH_STEP_SIZE) as usize);
    }

    /** @brief `ExcludeSteepSlopes`. */
    pub fn exclude_steep_slopes(&mut self) {
        self.filter.exclude = nav::STEEP_SLOPES;
    }

    /** @brief `FillTargetAllowedFlags` from the target's abilities. */
    pub fn fill_target_allowed_flags(&mut self, target: Mover) {
        self.target_allowed_flags = 0;
        if target.can_swim {
            self.target_allowed_flags |= nav::WATER | nav::SLIME | nav::MAGMA;
        }
        if target.can_walk {
            self.target_allowed_flags |= nav::GROUND;
        }
        if !target.is_player {
            self.target_allowed_flags |= nav::STEEP_SLOPES;
        }
    }

    /** @brief The point path; the first point is the start. */
    pub fn points(&self) -> &[Point] {
        &self.points
    }

    /** @brief `getPathType`. */
    pub fn path_type(&self) -> u32 {
        self.kind
    }

    /** @brief `getActualEndPosition`. */
    pub fn actual_end(&self) -> Point {
        self.actual_end
    }

    /** @brief `Length`: summed segment lengths. */
    pub fn length(&self) -> f32 {
        self.points
            .windows(2)
            .map(|w| dist_sqr(w[0], w[1]).sqrt())
            .sum()
    }

    /** @brief `calculate`: builds the path from `start` to `dest`; `nav` is None on maps without navmesh. */
    pub fn calculate(
        &mut self,
        nav: Option<&NavQuery>,
        env: &dyn PathEnv,
        start: Point,
        dest: Point,
        force_dest: bool,
    ) {
        self.points.clear();
        self.end = dest;
        self.actual_end = dest;
        self.start = start;
        self.force_destination = force_dest;
        self.kind = path_type::BLANK;

        let query = match nav {
            Some(q)
                if !self.mover.ignore_pathfinding
                    && q.mesh().have_tile(to_detour(start))
                    && q.mesh().have_tile(to_detour(dest)) =>
            {
                q
            }
            _ => {
                self.build_shortcut();
                self.kind = path_type::NORMAL | path_type::NOT_USING_PATH;
                return;
            }
        };
        // C++ checks for a precalculated path here, but it clears the points first, so that branch never runs.
        self.build_poly_path(query, env, start, dest);
        if self.kind & path_type::NOPATH != 0 && env.in_no_movement_area() {
            self.build_shortcut();
            self.kind = path_type::NORMAL | path_type::NOT_USING_PATH;
        }
    }

    /** @brief `getPolyByLocation`: (poly, distance to it); poly 0 when none. */
    fn poly_by_location(&self, query: &NavQuery, point: [f32; 3], allowed: u16) -> (u64, f32) {
        let filter = Filter {
            include: self.filter.include | allowed,
            exclude: 0,
        };
        let (r, closest) = find_walk_poly(query, point, filter, 10.0);
        if r != 0 {
            (r, vdist(closest, point))
        } else {
            (0, 0.0)
        }
    }

    /** @brief `BuildPolyPath`. */
    fn build_poly_path(
        &mut self,
        query: &NavQuery,
        env: &dyn PathEnv,
        start_pos: Point,
        end_pos: Point,
    ) {
        let start_point = to_detour(start_pos);
        let mut end_point = to_detour(end_pos);
        let m = self.mover;
        let can_swim_to_dest =
            m.can_swim && env.is_swimmable(start_pos) && env.is_swimmable(end_pos);

        if can_swim_to_dest || m.can_fly {
            if !env.collides(start_pos, end_pos) {
                if can_swim_to_dest {
                    self.build_underwater_path(env);
                } else {
                    self.build_shortcut();
                    self.kind = path_type::NORMAL | path_type::NOT_USING_PATH | path_type::FLYPATH;
                }
                return;
            } else if m.can_fly {
                self.force_destination = true;
            }
        }
        let (start_poly, dist_start) = self.poly_by_location(query, start_point, 0);
        let (end_poly, dist_end) =
            self.poly_by_location(query, end_point, self.target_allowed_flags);

        if start_poly == 0 || end_poly == 0 {
            self.build_shortcut();
            let swimmable_hole = (start_poly == 0 && env.is_swimmable(start_pos))
                || (end_poly == 0 && env.is_swimmable(end_pos));
            self.kind = if swimmable_hole {
                if m.can_swim {
                    path_type::NORMAL | path_type::NOT_USING_PATH
                } else {
                    path_type::NOPATH
                }
            } else if !m.is_player && m.can_fly {
                path_type::NORMAL | path_type::NOT_USING_PATH | path_type::FLYPATH
            } else {
                path_type::NOPATH
            };
            return;
        }

        if dist_start > 7.0 || dist_end > 7.0 {
            if can_swim_to_dest {
                self.build_underwater_path(env);
                return;
            }
            if m.can_fly {
                self.build_shortcut();
                self.kind = path_type::NORMAL | path_type::NOT_USING_PATH;
                return;
            }
            if let Ok(p) = query.closest_point_on_poly_boundary(end_poly, end_point) {
                end_point = p;
                self.actual_end = from_detour(end_point);
            }
            if !(m.can_swim && env.is_swimmable(self.actual_end)) {
                self.kind = path_type::INCOMPLETE;
            }
        }

        let n = self.polys.len();
        let start_index = self.polys.iter().position(|&p| p == start_poly);
        let end_index =
            start_index.and_then(|s| (s + 1..n).rev().find(|&i| self.polys[i] == end_poly));

        match (start_index, end_index) {
            (Some(s), Some(e)) => {
                // Moved along the old corridor and the target stayed on it: cut the sub path out.
                self.polys = self.polys[s..=e].to_vec();
            }
            (Some(s), None) => {
                // Keep ~80% of the old corridor and search only the suffix: a sub path of an optimal path is optimal.
                let len = n - s;
                let mut prefix = (len as f32 * 0.8 + 0.5) as usize;
                self.polys = self.polys[s..s + prefix].to_vec();
                let mut suffix_start = self.polys[prefix - 1];
                let suffix_end = match query.closest_point_on_poly(suffix_start, end_point) {
                    Ok((p, _)) => p,
                    Err(_) => {
                        // An off-mesh connection as the last polygon: retry with the one before.
                        prefix -= 1;
                        let retry = if prefix > 0 {
                            suffix_start = self.polys[prefix - 1];
                            query.closest_point_on_poly(suffix_start, end_point).ok()
                        } else {
                            None
                        };
                        match retry {
                            Some((p, _)) => p,
                            None => {
                                self.build_shortcut();
                                self.kind = path_type::NOPATH;
                                return;
                            }
                        }
                    }
                };
                let (st, suffix) = query.find_path(
                    suffix_start,
                    end_poly,
                    suffix_end,
                    end_point,
                    self.filter,
                    MAX_PATH_LENGTH - prefix,
                );
                // C++ logs a failed suffix and keeps the prefix, hoping the next update recovers.
                let _ = st;
                self.polys.truncate(prefix - 1);
                self.polys.extend_from_slice(&suffix);
            }
            _ => {
                self.clear();
                let (st, polys) = query.find_path(
                    start_poly,
                    end_poly,
                    start_point,
                    end_point,
                    self.filter,
                    MAX_PATH_LENGTH,
                );
                if polys.is_empty() || failed(st) {
                    self.build_shortcut();
                    self.kind = path_type::NOPATH;
                    return;
                }
                self.polys = polys;
            }
        }

        self.kind = if self.polys.last() == Some(&end_poly)
            && self.kind & (path_type::INCOMPLETE | path_type::NOPATH) == 0
        {
            path_type::NORMAL
        } else {
            path_type::INCOMPLETE
        };
        self.build_point_path(query, start_point, end_point);
    }

    /** @brief `BuildPointPath`. */
    fn build_point_path(&mut self, query: &NavQuery, start_point: [f32; 3], end_point: [f32; 3]) {
        let (st, pts) = if self.use_straight_path {
            let (st, sp) = query.find_straight_path(
                start_point,
                end_point,
                &self.polys,
                self.point_path_limit,
                0,
            );
            (st, sp.into_iter().map(|p| p.pos).collect::<Vec<_>>())
        } else {
            self.find_smooth_path(query, start_point, end_point)
        };
        if pts.len() < 2 || failed(st) {
            self.build_shortcut();
            self.kind = path_type::NOPATH;
            return;
        }
        self.points = pts.into_iter().map(from_detour).collect();
        self.actual_end = *self.points.last().expect("2 points");

        let force = self.force_destination
            && (self.kind & path_type::NORMAL == 0
                || !in_range(self.end, self.actual_end, 1.0, 1.0));
        if force {
            // Keep the partial path when it already ends near the destination.
            if dist_sqr(self.actual_end, self.end) < 0.3 * dist_sqr(self.start, self.end) {
                self.actual_end = self.end;
                *self.points.last_mut().expect("2 points") = self.end;
            } else {
                self.actual_end = self.end;
                self.build_shortcut();
            }
            self.kind |= path_type::DEST_FORCED;
            if self.mover.can_fly {
                self.kind |= path_type::FLYPATH;
            }
        }
    }

    /** @brief `clear`. */
    fn clear(&mut self) {
        self.polys.clear();
        self.points.clear();
    }

    /** @brief `BuildShortcut`: straight line from start to the actual end. */
    fn build_shortcut(&mut self) {
        self.clear();
        self.points = vec![self.start, self.actual_end];
        self.kind = path_type::SHORTCUT;
        if self.mover.can_fly {
            self.kind |= path_type::FLYPATH | path_type::NORMAL;
        }
    }

    /** @brief `BuildUnderwaterPath`. */
    fn build_underwater_path(&mut self, env: &dyn PathEnv) {
        self.clear();
        self.points = vec![self.start, self.actual_end];
        let Some(level) = env.liquid_level(self.actual_end) else {
            self.kind = path_type::SHORTCUT;
            if self.mover.can_walk {
                self.kind |= path_type::NORMAL;
                self.points[1][2] = env.ground_z(self.points[1]);
            } else {
                self.kind |= path_type::INCOMPLETE;
                self.points[1] = self.start;
            }
            return;
        };
        self.kind = path_type::BLANK;
        if self.points[1][2] > level && !self.mover.can_fly {
            // C++ then tests z > level + 2 after clamping, which never holds.
            self.points[1][2] = level;
        }
        self.kind |= path_type::NORMAL | path_type::UNDERWATER;
    }

    /** @brief `getSteerTarget`: (steer position with the start's height, flags, polygon). */
    fn steer_target(
        &self,
        query: &NavQuery,
        start: [f32; 3],
        end: [f32; 3],
        min_dist: f32,
        polys: &[u64],
    ) -> Option<([f32; 3], u8, u64)> {
        let (st, steer) = query.find_straight_path(start, end, polys, 3, 0);
        if steer.is_empty() || failed(st) {
            return None;
        }
        let p = steer.iter().find(|p| {
            p.flags & DT_STRAIGHTPATH_OFFMESH_CONNECTION != 0
                || !in_range_yzx(p.pos, start, min_dist, 1000.0)
        })?;
        let mut pos = p.pos;
        pos[1] = start[1];
        Some((pos, p.flags, p.poly))
    }

    /** @brief `findSmoothPath`: walks the corridor in small steps, each snapped to the mesh surface. */
    fn find_smooth_path(
        &self,
        query: &NavQuery,
        start: [f32; 3],
        end: [f32; 3],
    ) -> (Status, Vec<[f32; 3]>) {
        const FAIL: Status = detour_sys::DT_FAILURE;
        let max = self.point_path_limit;
        let mut polys = self.polys.clone();
        let mut out: Vec<[f32; 3]> = Vec::new();
        let Ok(mut iter) = query.closest_point_on_poly_boundary(polys[0], start) else {
            return (FAIL, out);
        };
        let Ok(mut target) = query.closest_point_on_poly_boundary(polys[polys.len() - 1], end)
        else {
            return (FAIL, out);
        };
        out.push(iter);

        while !polys.is_empty() && out.len() < max {
            let Some((steer, steer_flag, steer_ref)) =
                self.steer_target(query, iter, target, SMOOTH_PATH_SLOP, &polys)
            else {
                break;
            };
            let end_of_path = steer_flag & DT_STRAIGHTPATH_END != 0;
            let off_mesh = steer_flag & DT_STRAIGHTPATH_OFFMESH_CONNECTION != 0;

            let delta = [steer[0] - iter[0], steer[1] - iter[1], steer[2] - iter[2]];
            let mut len = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
            // Do not step past the end of the path or an off-mesh link.
            if (end_of_path || off_mesh) && len < SMOOTH_PATH_STEP_SIZE {
                len = 1.0;
            } else if len < SMOOTH_PATH_STEP_SIZE * 4.0 {
                len = SMOOTH_PATH_STEP_SIZE / len;
            } else {
                len = SMOOTH_PATH_STEP_SIZE * 4.0 / len;
            }
            let move_target = [
                iter[0] + delta[0] * len,
                iter[1] + delta[1] * len,
                iter[2] + delta[2] * len,
            ];

            let Ok((mut result, visited)) =
                query.move_along_surface(polys[0], iter, move_target, self.filter, 16)
            else {
                return (FAIL, out);
            };
            fixup_corridor(&mut polys, MAX_PATH_LENGTH, &visited);
            fixup_shortcuts(&mut polys, query);

            if let Ok(h) = query.poly_height(polys[0], result) {
                result[1] = h;
            }
            result[1] += 0.5;
            iter = result;

            if end_of_path && in_range_yzx(iter, steer, SMOOTH_PATH_SLOP, 1.0) {
                if let Ok(h) = query.poly_height(polys[0], target) {
                    target[1] = h + 0.5;
                    iter = target;
                }
                if out.len() < max {
                    out.push(iter);
                }
                break;
            } else if off_mesh && in_range_yzx(iter, steer, SMOOTH_PATH_SLOP, 1.0) {
                let mut prev = 0u64;
                let mut poly = polys[0];
                let mut npos = 0;
                while npos < polys.len() && poly != steer_ref {
                    prev = poly;
                    poly = polys[npos];
                    npos += 1;
                }
                polys.drain(..npos);
                if let Ok((a, b)) = query.mesh().offmesh_endpoints(prev, poly) {
                    if out.len() < max {
                        out.push(a);
                    }
                    iter = b;
                    // C++ reads polys[0] here even when the corridor ran empty; treat that as a failure.
                    let Some(&first) = polys.first() else {
                        return (FAIL, out);
                    };
                    let Ok(h) = query.poly_height(first, iter) else {
                        return (FAIL, out);
                    };
                    iter[1] = h + 0.2;
                }
            }

            if out.len() < max {
                out.push(iter);
            }
        }
        let st = if out.len() < MAX_POINT_PATH_LENGTH {
            detour_sys::DT_SUCCESS
        } else {
            FAIL
        };
        (st, out)
    }
}
