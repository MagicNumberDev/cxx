use cxx_test_suite::module::Transform;
use std::rc::Rc;

fn main() {
    let rc = Rc::new(5);
    let _transform = Transform::new(move |n| n + *rc);
}
