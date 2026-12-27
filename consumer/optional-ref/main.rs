mod borrow;
use borrow::choose;

fn main() {
    let (mut a, b) = (7, 9);
    assert!(choose(None, None).is_none());
    let first = choose(Some(&a), Some(&b)).unwrap();
    let alias = choose(Some(first), None).unwrap();
    let rebound = choose(None, Some(&b)).unwrap();
    assert!(std::ptr::eq(first, &a));
    assert!(std::ptr::eq(alias, first));
    assert!(std::ptr::eq(rebound, &b));
    a += 1;
    assert_eq!((a, b), (8, 9));
}
