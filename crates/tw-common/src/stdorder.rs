/*!
 * @brief Iteration order of the C++ containers the server iterates for output. `std::unordered_map` with
 * integer keys (libstdc++ of GCC 13, identity hash, max load factor 1): a singly linked node list with
 * per-bucket entry points; a key going into an empty bucket is put at the front of the list, otherwise
 * at the front of its bucket's run. Growing the table relinks the nodes in list order the same way.
 */

/** @brief (element count at insertion, bucket count from then on), measured from libstdc++. */
const GROWTH: [(usize, usize); 9] =
    [(1, 13), (14, 29), (30, 59), (60, 127), (128, 257), (258, 541), (542, 1109), (1110, 2357), (2358, 5087)];

/** @brief Bucket count a table holding `n` elements has after inserting the n-th. */
fn buckets_for(n: usize) -> usize {
    GROWTH.iter().rev().find(|(at, _)| n >= *at).map_or(1, |&(_, b)| b)
}

/** @brief Relinks `list` (iteration order) into `nb` buckets as `_M_rehash_aux` does; returns the new
 * order and each bucket's "before" node (`None` = list head). */
fn relink(list: &[u32], nb: usize) -> Vec<u32> {
    // Node order as a vector, bucket entry = index of the node before the bucket's run (usize::MAX = head).
    let mut order: Vec<u32> = Vec::with_capacity(list.len());
    let mut before: Vec<Option<usize>> = vec![None; nb];
    let mut has: Vec<bool> = vec![false; nb];
    for &k in list {
        insert(&mut order, &mut before, &mut has, nb, k);
    }
    order
}

/** @brief One unique insert into the bucket structure (positions are indices into `order`). */
fn insert(order: &mut Vec<u32>, before: &mut [Option<usize>], has: &mut [bool], nb: usize, k: u32) {
    let b = k as usize % nb;
    if has[b] {
        // after the bucket's before-node
        let pos = match before[b] {
            None => 0,
            Some(i) => i + 1,
        };
        order.insert(pos, k);
        shift(before, pos);
    } else {
        // front of the whole list; the bucket of the old first node now starts after the new node
        order.insert(0, k);
        shift(before, 0);
        if order.len() > 1 {
            let nb2 = order[1] as usize % nb;
            before[nb2] = Some(0);
        }
        before[b] = None;
        has[b] = true;
    }
}

/** @brief Keeps before-node indices valid after inserting at `pos`. */
fn shift(before: &mut [Option<usize>], pos: usize) {
    for e in before.iter_mut().flatten() {
        if *e >= pos {
            *e += 1;
        }
    }
}

/** @brief Iteration order of a `std::unordered_map<uint32, T>` after inserting `keys` (unique) in order. */
pub fn unordered_map_order(keys: &[u32]) -> Vec<u32> {
    let mut order: Vec<u32> = Vec::new();
    let mut nb = 1;
    for (i, &k) in keys.iter().enumerate() {
        let want = buckets_for(i + 1);
        if want != nb {
            nb = want;
            order = relink(&order, nb);
        }
        // rebuild bucket entry points for the current order (cheap at these sizes)
        let mut before: Vec<Option<usize>> = vec![None; nb];
        let mut has = vec![false; nb];
        for (j, &x) in order.iter().enumerate() {
            let b = x as usize % nb;
            if !has[b] {
                has[b] = true;
                before[b] = if j == 0 { None } else { Some(j - 1) };
            }
        }
        insert(&mut order, &mut before, &mut has, nb, k);
    }
    order
}

/** @brief Bucket counts a growing table goes through (each step at least doubles, as measured). */
const CHAIN: [usize; 10] = [1, 13, 29, 59, 127, 257, 541, 1109, 2357, 5087];

/** @brief A `std::unordered_map<uint32, T>`'s key order under inserts and erases (the table never shrinks;
 * it grows when an insert would exceed one element per bucket). */
#[derive(Clone, Debug, Default)]
pub struct UnorderedOrder {
    order: Vec<u32>,
    buckets: usize,
}

impl UnorderedOrder {
    /** @brief An empty table (one bucket). */
    pub fn new() -> Self {
        Self { order: Vec::new(), buckets: 1 }
    }

    /** @brief Inserts a key if absent (`operator[]` / `insert`). */
    pub fn insert(&mut self, k: u32) {
        if self.order.contains(&k) {
            return;
        }
        let limit = if self.buckets <= 1 { 0 } else { self.buckets };
        if self.order.len() + 1 > limit {
            let next = CHAIN.iter().copied().find(|&b| b > self.buckets).unwrap_or(self.buckets * 2 + 1);
            self.buckets = next;
            self.order = relink(&self.order, next);
        }
        let nb = self.buckets;
        let mut before: Vec<Option<usize>> = vec![None; nb];
        let mut has = vec![false; nb];
        for (j, &x) in self.order.iter().enumerate() {
            let b = x as usize % nb;
            if !has[b] {
                has[b] = true;
                before[b] = if j == 0 { None } else { Some(j - 1) };
            }
        }
        insert(&mut self.order, &mut before, &mut has, nb, k);
    }

    /** @brief Erases a key (other keys keep their relative order). */
    pub fn erase(&mut self, k: u32) {
        self.order.retain(|&x| x != k);
    }

    /** @brief Keys in iteration order. */
    pub fn keys(&self) -> &[u32] {
        &self.order
    }
}
