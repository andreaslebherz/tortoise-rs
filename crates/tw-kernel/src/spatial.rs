/*!
 * @brief A map's spatial index: entities in a generational arena, each linked into the cell its position
 * falls in. Range queries visit the cells of a square around a point, row by row, each cell's entities in
 * insertion order, so the visiting order never depends on hashing or addresses.
 */

use crate::arena::{Arena, EntityId};
use crate::cells::{CELL_SIZE, CELLS, CellCoord, CellGrid};

/** @brief One indexed entity: its payload, position and the cell it is linked into. */
struct Slot<T> {
    value: T,
    pos: [f32; 2],
    cell: Option<CellCoord>,
}

/** @brief Entities of one map by cell. */
pub struct SpatialIndex<T> {
    arena: Arena<Slot<T>>,
    cells: CellGrid,
}

impl<T> Default for SpatialIndex<T> {
    fn default() -> Self {
        Self {
            arena: Arena::default(),
            cells: CellGrid::default(),
        }
    }
}

impl<T> SpatialIndex<T> {
    /** @brief Adds an entity at a position; positions outside the map are kept but never found. */
    pub fn insert(&mut self, value: T, x: f32, y: f32) -> EntityId {
        let cell = CellCoord::of(x, y);
        let id = self.arena.insert(Slot {
            value,
            pos: [x, y],
            cell,
        });
        if let Some(c) = cell {
            self.cells.insert(c, id);
        }
        id
    }

    /** @brief Moves an entity; it changes cell lists only when it crosses a cell border. */
    pub fn relocate(&mut self, id: EntityId, x: f32, y: f32) {
        let new_cell = CellCoord::of(x, y);
        let Some(slot) = self.arena.get_mut(id) else {
            return;
        };
        slot.pos = [x, y];
        let old_cell = slot.cell;
        if old_cell == new_cell {
            return;
        }
        slot.cell = new_cell;
        if let Some(c) = old_cell {
            self.cells.remove(c, id);
        }
        if let Some(c) = new_cell {
            self.cells.insert(c, id);
        }
    }

    /** @brief Removes an entity and returns its payload. */
    pub fn remove(&mut self, id: EntityId) -> Option<T> {
        let slot = self.arena.remove(id)?;
        if let Some(c) = slot.cell {
            self.cells.remove(c, id);
        }
        Some(slot.value)
    }

    /** @brief The payload of an entity. */
    pub fn get(&self, id: EntityId) -> Option<&T> {
        self.arena.get(id).map(|s| &s.value)
    }

    /**
     * @brief Entities in the cells that a circle of `radius` around (x, y) touches, with their positions.
     * A superset of the circle: callers apply their own distance rule.
     */
    pub fn near(&self, x: f32, y: f32, radius: f32) -> Vec<(EntityId, &T, [f32; 2])> {
        let mut out = Vec::new();
        let (Some(lo), Some(hi)) = (
            CellCoord::of(x - radius, y - radius),
            CellCoord::of(x + radius, y + radius),
        ) else {
            return self.near_clamped(x, y, radius);
        };
        self.collect(lo, hi, &mut out);
        out
    }

    /** @brief `near` for squares that reach past the map edge: clamp the cell range instead. */
    fn near_clamped(&self, x: f32, y: f32, radius: f32) -> Vec<(EntityId, &T, [f32; 2])> {
        let clamp = |v: f32| {
            v.clamp(
                -(CELLS as f32) * CELL_SIZE / 2.0 + 1.0,
                (CELLS as f32) * CELL_SIZE / 2.0 - 1.0,
            )
        };
        let mut out = Vec::new();
        if let (Some(lo), Some(hi)) = (
            CellCoord::of(clamp(x - radius), clamp(y - radius)),
            CellCoord::of(clamp(x + radius), clamp(y + radius)),
        ) {
            self.collect(lo, hi, &mut out);
        }
        out
    }

    /** @brief Visits the cell rectangle between two corners (cell coordinates may come in either order). */
    fn collect<'a>(
        &'a self,
        a: CellCoord,
        b: CellCoord,
        out: &mut Vec<(EntityId, &'a T, [f32; 2])>,
    ) {
        let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
        let (y0, y1) = (a.y.min(b.y), a.y.max(b.y));
        for cy in y0..=y1 {
            for cx in x0..=x1 {
                for &id in self.cells.entities(CellCoord { x: cx, y: cy }) {
                    if let Some(slot) = self.arena.get(id) {
                        out.push((id, &slot.value, slot.pos));
                    }
                }
            }
        }
    }

    /** @brief Number of entities. */
    pub fn len(&self) -> usize {
        self.arena.len()
    }

    /** @brief Whether the index is empty. */
    pub fn is_empty(&self) -> bool {
        self.arena.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /** @brief Queries find what is near, not what is far; relocation moves an entity between cells. */
    fn near_and_relocate() {
        let mut idx = SpatialIndex::default();
        let a = idx.insert("a", 0.0, 0.0);
        idx.insert("b", 100.0, 0.0);
        idx.insert("far", 5000.0, 5000.0);
        fn names(v: Vec<(EntityId, &&'static str, [f32; 2])>) -> Vec<&'static str> {
            v.into_iter().map(|(_, n, _)| *n).collect()
        }
        let mut found = names(idx.near(0.0, 0.0, 150.0));
        found.sort();
        assert_eq!(found, vec!["a", "b"]);
        idx.relocate(a, 4990.0, 4990.0);
        let mut found = names(idx.near(5000.0, 5000.0, 50.0));
        found.sort();
        assert_eq!(found, vec!["a", "far"]);
        assert_eq!(idx.remove(a), Some("a"));
        assert_eq!(names(idx.near(5000.0, 5000.0, 50.0)), vec!["far"]);
    }
}
