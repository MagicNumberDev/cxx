//! Explicit carrier for a business result. The exception ABI lives in result.rs.
use core::mem::ManuallyDrop;

#[repr(C)]
union Payload<T, E> {
    ok: ManuallyDrop<T>,
    err: ManuallyDrop<E>,
}

// Keep the layout and tags in sync with rust::Result in include/cxx.h.
#[doc(hidden)]
#[repr(C)]
pub struct RustResult<T, E> {
    payload: Payload<T, E>,
    tag: u8,
}

impl<T, E> RustResult<T, E> {
    pub fn from_result(result: Result<T, E>) -> Self {
        match result {
            Ok(value) => Self {
                payload: Payload {
                    ok: ManuallyDrop::new(value),
                },
                tag: 0,
            },
            Err(error) => Self {
                payload: Payload {
                    err: ManuallyDrop::new(error),
                },
                tag: 1,
            },
        }
    }

    /// # Panics
    /// Panics if C++ passes a moved-from `rust::Result` across the bridge.
    pub fn into_result(self) -> Result<T, E> {
        let mut this = ManuallyDrop::new(self);
        // SAFETY: only read the initialized member. The destructor is disarmed.
        unsafe {
            match this.tag {
                0 => Ok(ManuallyDrop::take(&mut this.payload.ok)),
                1 => Err(ManuallyDrop::take(&mut this.payload.err)),
                _ => panic!("moved-from rust::Result"),
            }
        }
    }
}

impl<T, E> Drop for RustResult<T, E> {
    fn drop(&mut self) {
        // SAFETY: the tag names the only initialized member.
        unsafe {
            match self.tag {
                0 => ManuallyDrop::drop(&mut self.payload.ok),
                1 => ManuallyDrop::drop(&mut self.payload.err),
                _ => {}
            }
        }
    }
}

#[cfg(all(test, feature = "alloc", target_has_atomic = "ptr"))]
mod tests;
