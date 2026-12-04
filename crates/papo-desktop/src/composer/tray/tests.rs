//! The order rules; tiles themselves need SDK handles, which the shell
//! tests make.
use super::move_item;

#[test]
fn an_item_moves_one_place_and_stops_at_the_ends() {
    let mut items = vec![1, 2, 3];
    assert!(move_item(&mut items, 0, 1));
    assert_eq!(items, [2, 1, 3]);
    assert!(!move_item(&mut items, 2, 3));
    assert_eq!(items, [2, 1, 3]);
}

#[test]
fn a_dragged_item_lands_where_it_was_dropped() {
    let mut items = vec![1, 2, 3, 4];
    assert!(move_item(&mut items, 0, 2));
    assert_eq!(items, [2, 3, 1, 4]);
    assert!(move_item(&mut items, 3, 0));
    assert_eq!(items, [4, 2, 3, 1]);
    assert!(!move_item(&mut items, 1, 1));
}
