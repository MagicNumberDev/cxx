use core::ffi::c_void;
use core::ops::{Deref, DerefMut};
use core::slice;

/// A borrowed, dynamic-extent C++20 `std::span` passed by value.
///
/// `CxxSpan<&[T]>` reads a `std::span<const T>`. `CxxSpan<&mut [T]>` grants
/// exclusive access to a `std::span<T>` and cannot be copied. The foreign
/// owner must guarantee valid initialized storage, length, alignment and
/// aliasing for the entire borrow, even across calls back into Rust.
///
/// ```compile_fail
/// let mut data = [1, 2];
/// let span = cxx::CxxSpan::from(&mut data[..]);
/// let moved = span;
/// span.into_inner()[0] = 5;
/// ```
/// ```compile_fail
/// let data = [1, 2];
/// let mut span = cxx::CxxSpan::from(&data[..]);
/// span[0] = 5;
/// ```
#[derive(Clone, Copy, Debug)]
pub struct CxxSpan<S>(S);

impl<S> CxxSpan<S> {
    /// Returns the original borrowed slice, consuming the view.
    pub fn into_inner(self) -> S {
        self.0
    }
}

impl<'a, T> From<&'a [T]> for CxxSpan<&'a [T]> {
    fn from(slice: &'a [T]) -> Self {
        Self(slice)
    }
}
impl<'a, T> From<&'a mut [T]> for CxxSpan<&'a mut [T]> {
    fn from(slice: &'a mut [T]) -> Self {
        Self(slice)
    }
}
impl<S: Deref> Deref for CxxSpan<S> {
    type Target = S::Target;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl<S: DerefMut> DerefMut for CxxSpan<S> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

#[doc(hidden)]
#[repr(C)]
pub struct SpanRepr<P> {
    data: P,
    len: usize,
}

impl<T> From<CxxSpan<&[T]>> for SpanRepr<*const c_void> {
    fn from(span: CxxSpan<&[T]>) -> Self {
        Self {
            data: span.0.as_ptr().cast(),
            len: span.len(),
        }
    }
}
impl<T> From<CxxSpan<&mut [T]>> for SpanRepr<*mut c_void> {
    fn from(span: CxxSpan<&mut [T]>) -> Self {
        Self {
            data: span.0.as_mut_ptr().cast(),
            len: span.len(),
        }
    }
}
impl SpanRepr<*const c_void> {
    pub unsafe fn into_span<'a, T>(self) -> CxxSpan<&'a [T]> {
        // SAFETY: the foreign contract guarantees a readable slice. The
        // empty special case permits the null pointer of a default span.
        CxxSpan(if self.len == 0 {
            &[]
        } else {
            unsafe { slice::from_raw_parts(self.data.cast(), self.len) }
        })
    }
}
impl SpanRepr<*mut c_void> {
    pub unsafe fn into_span<'a, T>(self) -> CxxSpan<&'a mut [T]> {
        // SAFETY: the foreign contract additionally guarantees exclusivity.
        CxxSpan(if self.len == 0 {
            &mut []
        } else {
            unsafe { slice::from_raw_parts_mut(self.data.cast(), self.len) }
        })
    }
}
