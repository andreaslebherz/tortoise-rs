/*!
 * @brief Generational arena: entities addressed by (index, generation), slots reused without dangling ids.
 */

/** @brief Handle to an entity; stale handles (freed and reused slot) resolve to nothing. */
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EntityId {
    pub index: u32,
    pub generation: u32,
}

/** @brief Dense storage with free-list reuse; iteration order is slot order (deterministic). */
pub struct Arena<T> {
    slots: Vec<(u32, Option<T>)>,
    free: Vec<u32>,
    len: usize,
}

impl<T> Default for Arena<T> {
    /** @brief Empty arena. */
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
            len: 0,
        }
    }
}

impl<T> Arena<T> {
    /** @brief Stores a value; reuses the most recently freed slot (LIFO, deterministic). */
    pub fn insert(&mut self, value: T) -> EntityId {
        self.len += 1;
        if let Some(index) = self.free.pop() {
            let slot = &mut self.slots[index as usize];
            slot.0 = slot.0.wrapping_add(1);
            slot.1 = Some(value);
            return EntityId {
                index,
                generation: slot.0,
            };
        }
        let index = self.slots.len() as u32;
        self.slots.push((0, Some(value)));
        EntityId {
            index,
            generation: 0,
        }
    }

    /** @brief Removes and returns the value; `None` for stale or unknown ids. */
    pub fn remove(&mut self, id: EntityId) -> Option<T> {
        let slot = self.slots.get_mut(id.index as usize)?;
        if slot.0 != id.generation {
            return None;
        }
        let value = slot.1.take()?;
        self.free.push(id.index);
        self.len -= 1;
        Some(value)
    }

    /** @brief Shared access. */
    pub fn get(&self, id: EntityId) -> Option<&T> {
        let slot = self.slots.get(id.index as usize)?;
        if slot.0 == id.generation {
            slot.1.as_ref()
        } else {
            None
        }
    }

    /** @brief Exclusive access. */
    pub fn get_mut(&mut self, id: EntityId) -> Option<&mut T> {
        let slot = self.slots.get_mut(id.index as usize)?;
        if slot.0 == id.generation {
            slot.1.as_mut()
        } else {
            None
        }
    }

    /** @brief Number of live entities. */
    pub fn len(&self) -> usize {
        self.len
    }

    /** @brief True when empty. */
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /** @brief Live entities in slot order. */
    pub fn iter(&self) -> impl Iterator<Item = (EntityId, &T)> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(i, (generation, v))| {
                v.as_ref().map(|v| {
                    (
                        EntityId {
                            index: i as u32,
                            generation: *generation,
                        },
                        v,
                    )
                })
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /** @brief Reused slots get a new generation, so old handles no longer resolve. */
    fn stale_handles() {
        let mut a = Arena::default();
        let x = a.insert("x");
        assert_eq!(a.remove(x), Some("x"));
        let y = a.insert("y");
        assert_eq!(y.index, x.index);
        assert_ne!(y.generation, x.generation);
        assert_eq!(a.get(x), None);
        assert_eq!(a.get(y), Some(&"y"));
        assert_eq!(a.len(), 1);
    }
}
