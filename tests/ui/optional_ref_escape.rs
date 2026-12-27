#[path = "../../consumer/optional-ref/borrow.rs"]
mod borrow;

fn escape() -> &'static i32 {
    borrow::choose(Some(&i32::default()), None).unwrap()
}

fn mutate(value: &i32) {
    *borrow::choose(Some(value), None).unwrap() = 9;
}

fn main() {}
