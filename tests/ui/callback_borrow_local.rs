use cxx_test_suite::module::Transform;

fn main() {
    let text = String::from("borrowed");
    let _transform = Transform::new(|n| n + text.len() as i32);
}
