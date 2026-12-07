//! The unordered_map order emulation against 2000 random cases printed by libstdc++ (GCC 13).

use tw_common::stdorder::unordered_map_order;

#[test]
/** @brief Every case's iteration order equals the C++ one. */
fn matches_libstdcxx() {
    let text = include_str!("fixtures/unordered_map_order.txt");
    let mut lines = text.lines();
    let mut cases = 0;
    while let (Some(k), Some(o)) = (lines.next(), lines.next()) {
        let keys: Vec<u32> = k.split(' ').skip(1).map(|x| x.parse().unwrap()).collect();
        let order: Vec<u32> = o.split(' ').skip(1).map(|x| x.parse().unwrap()).collect();
        assert_eq!(unordered_map_order(&keys), order, "keys {keys:?}");
        cases += 1;
    }
    assert_eq!(cases, 2000);
}

#[test]
/** @brief The stateful table gives the same order as the one-shot function for insert-only use. */
fn stateful_matches() {
    let text = include_str!("fixtures/unordered_map_order.txt");
    for k in text.lines().step_by(2) {
        let keys: Vec<u32> = k.split(' ').skip(1).map(|x| x.parse().unwrap()).collect();
        let mut t = tw_common::stdorder::UnorderedOrder::new();
        for &x in &keys {
            t.insert(x);
        }
        assert_eq!(t.keys(), unordered_map_order(&keys).as_slice());
    }
}
