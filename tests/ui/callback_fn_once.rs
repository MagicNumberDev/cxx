use cxx_test_suite::module::Transform;

fn main() {
    let text = String::from("moved");
    let _transform = Transform::new(move |n| {
        drop(text);
        n
    });
}
