/*!
 * @brief The cell grid of a map: 1024x1024 cells of 533.33/16 yards, each with an insertion-ordered list of
 * entities. Compat mode visits cells and their contents in the C++ order, so lists keep insertion order and
 * removal preserves the order of the rest.
 */

use crate::arena::EntityId;

/** @brief Grids per map side. */
pub const GRIDS: u32 = 64;
/** @brief Cells per grid side (`MAX_NUMBER_OF_CELLS`). */
pub const CELLS_PER_GRID: u32 = 16;
/** @brief Cells per map side. */
pub const CELLS: u32 = GRIDS * CELLS_PER_GRID;
/** @brief Yards per grid. */
pub const GRID_SIZE: f32 = 533.333_3;
/** @brief Yards per cell. */
pub const CELL_SIZE: f32 = GRID_SIZE / CELLS_PER_GRID as f32;

/** @brief A cell coordinate (x, y in 0..CELLS). */
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CellCoord {
    pub x: u32,
    pub y: u32,
}

impl CellCoord {
    /**
     * @brief Cell of a world position, exactly as `MaNGOS::ComputeCellPair`: offsets in double, rounded by
     * `int(v + 512 + 0.5)`; note the C++ builds `CellPair(y_val, x_val)`, so the cell x comes from world y.
     */
    pub fn of(x: f32, y: f32) -> Option<Self> {
        let size = CELL_SIZE;
        let offset = size / 2.0;
        let center = f64::from(CELLS / 2);
        let x_val = ((f64::from(x) - f64::from(offset)) / f64::from(size) + center + 0.5) as i64;
        let y_val = ((f64::from(y) - f64::from(offset)) / f64::from(size) + center + 0.5) as i64;
        let (cx, cy) = (y_val, x_val);
        if !(0..CELLS as i64).contains(&cx) || !(0..CELLS as i64).contains(&cy) {
            return None;
        }
        Some(Self {
            x: cx as u32,
            y: cy as u32,
        })
    }

    /** @brief Linear index (`y * CELLS + x`, the C++ cell id). */
    pub fn id(self) -> usize {
        (self.y * CELLS + self.x) as usize
    }
}

/** @brief Per-cell entity lists; only cells that ever held something allocate. */
#[derive(Default)]
pub struct CellGrid {
    lists: std::collections::HashMap<usize, Vec<EntityId>>,
}

impl CellGrid {
    /** @brief Appends an entity to a cell (C++ links new objects into the cell's list). */
    pub fn insert(&mut self, cell: CellCoord, id: EntityId) {
        self.lists.entry(cell.id()).or_default().push(id);
    }

    /** @brief Removes an entity, keeping the order of the others. */
    pub fn remove(&mut self, cell: CellCoord, id: EntityId) -> bool {
        let Some(list) = self.lists.get_mut(&cell.id()) else {
            return false;
        };
        let Some(pos) = list.iter().position(|&e| e == id) else {
            return false;
        };
        list.remove(pos);
        true
    }

    /** @brief Entities of a cell in visiting order. */
    pub fn entities(&self, cell: CellCoord) -> &[EntityId] {
        self.lists.get(&cell.id()).map_or(&[], Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /** @brief Centre and offsets along each axis, with the C++ axis swap. */
    fn coordinates() {
        assert_eq!(CellCoord::of(0.0, 0.0), Some(CellCoord { x: 512, y: 512 }));
        assert_eq!(
            CellCoord::of(120.0, 0.0),
            Some(CellCoord { x: 512, y: 515 })
        );
        // -100 sits on a cell border (-3.5000002 cells); C++ truncation puts it in 508, so test inside a cell
        assert_eq!(
            CellCoord::of(0.0, -120.0),
            Some(CellCoord { x: 508, y: 512 })
        );
        assert_eq!(CellCoord::of(20000.0, 0.0), None);
    }

    #[test]
    /** @brief Removal keeps insertion order of the remaining entities. */
    fn order_preserved() {
        let mut g = CellGrid::default();
        let c = CellCoord { x: 1, y: 2 };
        let ids: Vec<EntityId> = (0..4)
            .map(|i| EntityId {
                index: i,
                generation: 0,
            })
            .collect();
        for &id in &ids {
            g.insert(c, id);
        }
        assert!(g.remove(c, ids[1]));
        assert_eq!(g.entities(c), &[ids[0], ids[2], ids[3]]);
    }
}
