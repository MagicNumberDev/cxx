use cxx_test_suite::module::templates::{self, HandleOfNode};

fn keep<T: 'static>(_: T) {}

fn main() {
    let handle = templates::c_template_make_handle(1);
    let borrowed: &'static HandleOfNode = &handle;
    keep(borrowed);
}
