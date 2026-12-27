use cxx_test_suite::module::templates;

fn main() {
    let function = templates::c_cxx_fn_make(1);
    let _copy = function.clone();
}
