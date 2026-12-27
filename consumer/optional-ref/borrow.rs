unsafe extern "C" {
    fn choose_ref(a: *const i32, b: *const i32) -> *const i32;
}

pub fn choose<'a>(a: Option<&'a i32>, b: Option<&'a i32>) -> Option<&'a i32> {
    let ptr = |v: Option<&i32>| v.map_or(std::ptr::null(), std::ptr::from_ref);
    // SAFETY: the synchronous shim retains nothing and returns only null or
    // one of these shared pointers. Both owners remain borrowed for 'a.
    unsafe { choose_ref(ptr(a), ptr(b)).as_ref() }
}
