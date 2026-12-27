include!("bridge.rs");

unsafe extern "C" {
    fn live_count() -> i32;
}

fn visit(_: &ffi::Node, p: &ffi::Point) -> u32 {
    assert_eq!((p.x, p.y), (29, 13));
    (p.x + p.y) as u32
}

fn main() {
    assert_eq!(std::mem::size_of::<ffi::Point>(), 8);
    assert_eq!(std::mem::align_of::<ffi::Point>(), 4);
    assert_eq!(std::mem::offset_of!(ffi::Point, x), 0);
    assert_eq!(std::mem::offset_of!(ffi::Point, y), 4);

    let v = ffi::nodes();
    assert_eq!(v.len(), 1);
    assert!(std::ptr::eq(ffi::first(&v), v.get(0).unwrap()));
    let owner = ffi::own();
    let shared = ffi::shared(&owner);
    let cloned = shared.clone();
    assert_eq!(unsafe { live_count() }, 3);
    drop((v, owner, shared));
    assert_eq!(unsafe { live_count() }, 1);
    drop(cloned);
    assert_eq!(unsafe { live_count() }, 0);
    println!("Rust/C++ cross-link, Point layout, ownership OK");
}
