// Hand-written example input; track this file in Git.
//! Standalone C++23 bridge for `std::expected` business results.
//!
//! C++ owns the containers, including the immovable value and error objects.
//! The bridge only projects references; C++ exceptions remain on CXX's outer
//! `Result` channel.

#[cxx::bridge(namespace = "expected23")]
mod ffi {
    unsafe extern "C++" {
        include!("generated.hpp");

        type Immobile;
        type Failure;
        type Same;

        fn immobile_id(value: &Immobile) -> i32;
        fn failure_code(error: &Failure) -> i32;
        fn same_id(value: &Same) -> i32;

        fn value_ref() -> &'static CxxExpected<Immobile, Failure>;
        fn error_ref() -> &'static CxxExpected<Immobile, Failure>;
        fn same_value_ref() -> &'static CxxExpected<Same, Same>;
        fn same_error_ref() -> &'static CxxExpected<Same, Same>;
        fn scalar_value_ref() -> &'static CxxExpected<i32, i32>;
        fn scalar_error_ref() -> &'static CxxExpected<i32, i32>;

        fn value_address(expected: &CxxExpected<Immobile, Failure>) -> *const Immobile;
        fn error_address(expected: &CxxExpected<Immobile, Failure>) -> *const Failure;
        fn same_value_address(expected: &CxxExpected<Same, Same>) -> *const Same;
        fn same_error_address(expected: &CxxExpected<Same, Same>) -> *const Same;
        fn scalar_address(expected: &CxxExpected<i32, i32>) -> *const i32;
        fn same_immobile_expected(
            a: &CxxExpected<Immobile, Failure>,
            b: &CxxExpected<Immobile, Failure>,
        ) -> bool;
        fn same_same_expected(a: &CxxExpected<Same, Same>, b: &CxxExpected<Same, Same>) -> bool;

        fn checked(has_value: bool, fail: bool) -> Result<&'static CxxExpected<Immobile, Failure>>;
        fn own_immobile(
            has_value: bool,
            id: i32,
        ) -> Result<UniquePtr<CxxExpected<Immobile, Failure>>>;
        fn own_same(has_value: bool, id: i32) -> Result<UniquePtr<CxxExpected<Same, Same>>>;
        fn live_expected() -> usize;

        fn call_rust_classify(expected: &CxxExpected<Immobile, Failure>) -> i32;
        fn call_rust_same(expected: &CxxExpected<Same, Same>) -> i32;
    }

    extern "Rust" {
        fn rust_classify(expected: &CxxExpected<Immobile, Failure>) -> i32;
        fn rust_same(expected: &CxxExpected<Same, Same>) -> i32;
    }
}

use cxx::CxxExpected;

fn rust_classify(expected: &CxxExpected<ffi::Immobile, ffi::Failure>) -> i32 {
    assert_eq!(expected.has_value(), expected.as_ref().is_ok());
    match expected.as_ref() {
        Ok(value) => ffi::immobile_id(value),
        Err(error) => -ffi::failure_code(error),
    }
}

fn rust_same(expected: &CxxExpected<ffi::Same, ffi::Same>) -> i32 {
    assert_eq!(expected.has_value(), expected.as_ref().is_ok());
    match expected.as_ref() {
        Ok(value) => ffi::same_id(value),
        Err(error) => -ffi::same_id(error),
    }
}

fn main() {
    // Initialize every C++ function-local static before taking the baseline.
    let value = ffi::value_ref();
    let error = ffi::error_ref();
    let same_value = ffi::same_value_ref();
    let same_error = ffi::same_error_ref();
    let scalar_value = ffi::scalar_value_ref();
    let scalar_error = ffi::scalar_error_ref();

    assert!(value.has_value());
    let borrowed_value = value.as_ref().ok().expect("value branch");
    assert_eq!(ffi::immobile_id(borrowed_value), 11);
    assert_eq!(
        std::ptr::from_ref(borrowed_value),
        ffi::value_address(value)
    );
    assert!(ffi::error_address(value).is_null());
    assert!(std::ptr::eq(value, ffi::value_ref()));
    assert!(ffi::same_immobile_expected(value, ffi::value_ref()));
    assert_eq!(ffi::call_rust_classify(value), 11);

    assert!(!error.has_value());
    let borrowed_error = error.as_ref().err().expect("error branch");
    assert_eq!(ffi::failure_code(borrowed_error), 29);
    assert_eq!(
        std::ptr::from_ref(borrowed_error),
        ffi::error_address(error)
    );
    assert!(ffi::value_address(error).is_null());
    assert!(std::ptr::eq(error, ffi::error_ref()));
    assert!(ffi::same_immobile_expected(error, ffi::error_ref()));
    assert_eq!(ffi::call_rust_classify(error), -29);

    // T and E are the same type; the Result variant selects the branch.
    assert!(same_value.has_value());
    let same_ok = same_value.as_ref().ok().expect("same value branch");
    assert_eq!(ffi::same_id(same_ok), 31);
    assert_eq!(
        std::ptr::from_ref(same_ok),
        ffi::same_value_address(same_value)
    );
    assert!(ffi::same_error_address(same_value).is_null());
    assert!(ffi::same_same_expected(same_value, ffi::same_value_ref()));
    assert_eq!(ffi::call_rust_same(same_value), 31);

    assert!(!same_error.has_value());
    let same_err = same_error.as_ref().err().expect("same error branch");
    assert_eq!(ffi::same_id(same_err), 47);
    assert_eq!(
        std::ptr::from_ref(same_err),
        ffi::same_error_address(same_error)
    );
    assert!(ffi::same_value_address(same_error).is_null());
    assert!(ffi::same_same_expected(same_error, ffi::same_error_ref()));
    assert_eq!(ffi::call_rust_same(same_error), -47);

    // Scalar duplicate types exercise the built-in implementations.
    assert!(scalar_value.has_value());
    let scalar_ok = scalar_value.as_ref().ok().expect("scalar value branch");
    assert_eq!(*scalar_ok, 41);
    assert_eq!(
        std::ptr::from_ref(scalar_ok),
        ffi::scalar_address(scalar_value)
    );
    assert!(!scalar_error.has_value());
    let scalar_err = scalar_error.as_ref().err().expect("scalar error branch");
    assert_eq!(*scalar_err, 73);
    assert_eq!(
        std::ptr::from_ref(scalar_err),
        ffi::scalar_address(scalar_error)
    );

    // A C++ business error is still Ok(&expected); only a thrown exception
    // becomes Err on the existing CXX Result channel.
    let checked_value = ffi::checked(true, false).expect("checked value");
    assert!(std::ptr::eq(checked_value, value));
    assert!(checked_value.has_value());
    let checked_error = ffi::checked(false, false).expect("checked error");
    assert!(std::ptr::eq(checked_error, error));
    assert!(!checked_error.has_value());
    assert!(ffi::checked(true, true).is_err());
    assert!(ffi::checked(false, true).is_err());

    let live = ffi::live_expected();
    {
        let owned_value = ffi::own_immobile(true, 51).expect("owned value");
        assert_eq!(ffi::live_expected(), live + 1);
        let expected = owned_value.as_ref().expect("non-null owned value");
        assert!(expected.has_value());
        let inner = expected.as_ref().ok().expect("owned value branch");
        assert_eq!(ffi::immobile_id(inner), 51);
        assert_eq!(std::ptr::from_ref(inner), ffi::value_address(expected));
        assert_eq!(ffi::call_rust_classify(expected), 51);
        let before_move = std::ptr::from_ref(expected);
        let moved = std::hint::black_box(owned_value);
        let expected = moved.as_ref().expect("moved non-null owned value");
        assert_eq!(std::ptr::from_ref(expected), before_move);
    }
    assert_eq!(ffi::live_expected(), live);

    {
        let owned_error = ffi::own_immobile(false, 67).expect("owned error");
        assert_eq!(ffi::live_expected(), live + 1);
        let expected = owned_error.as_ref().expect("non-null owned error");
        assert!(!expected.has_value());
        let inner = expected.as_ref().err().expect("owned error branch");
        assert_eq!(ffi::failure_code(inner), 67);
        assert_eq!(std::ptr::from_ref(inner), ffi::error_address(expected));
        assert_eq!(ffi::call_rust_classify(expected), -67);
    }
    assert_eq!(ffi::live_expected(), live);

    {
        let owned_same = ffi::own_same(true, 81).expect("owned same value");
        assert_eq!(ffi::live_expected(), live + 1);
        let expected = owned_same.as_ref().expect("non-null owned same");
        assert!(expected.has_value());
        let inner = expected.as_ref().ok().expect("owned same value branch");
        assert_eq!(ffi::same_id(inner), 81);
        assert_eq!(std::ptr::from_ref(inner), ffi::same_value_address(expected));
        assert_eq!(ffi::call_rust_same(expected), 81);
    }
    assert_eq!(ffi::live_expected(), live);

    {
        let owned_same = ffi::own_same(false, 83).expect("owned same error");
        assert_eq!(ffi::live_expected(), live + 1);
        let expected = owned_same.as_ref().expect("non-null owned same");
        assert!(!expected.has_value());
        let inner = expected.as_ref().err().expect("owned same error branch");
        assert_eq!(ffi::same_id(inner), 83);
        assert_eq!(std::ptr::from_ref(inner), ffi::same_error_address(expected));
        assert_eq!(ffi::call_rust_same(expected), -83);
    }
    assert_eq!(ffi::live_expected(), live);
}
