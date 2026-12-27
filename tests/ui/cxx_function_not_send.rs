use cxx_test_suite::module::templates::CxxFunction;

fn assert_send<T: Send>() {}

fn main() {
    assert_send::<cxx::UniquePtr<CxxFunction>>();
}
