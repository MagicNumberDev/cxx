use core::mem::MaybeUninit;

// Keep in sync with rust::Option in include/cxx.h. Never inspect a Rust
// Option's discriminant or use a payload niche as a cross-language tag.
#[doc(hidden)]
#[repr(C)]
pub struct RustOption<T> {
    value: MaybeUninit<T>,
    present: bool,
}

impl<T> RustOption<T> {
    pub fn from_option(value: Option<T>) -> Self {
        match value {
            Some(value) => Self {
                value: MaybeUninit::new(value),
                present: true,
            },
            None => Self {
                value: MaybeUninit::uninit(),
                present: false,
            },
        }
    }

    pub fn into_option(mut self) -> Option<T> {
        if !self.present {
            return None;
        }
        self.present = false;
        // SAFETY: the live tag proves initialization and is consumed once.
        Some(unsafe { self.value.assume_init_read() })
    }
}

impl<T> Drop for RustOption<T> {
    fn drop(&mut self) {
        if self.present {
            // SAFETY: only the live alternative requires destruction.
            unsafe { self.value.assume_init_drop() }
        }
    }
}
