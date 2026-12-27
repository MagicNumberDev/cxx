//! Shared projections of opaque C++ specializations. Only C++ computes
//! element addresses. Projection never constructs a Rust reference to an
//! object reached via an aliased native credential.
use crate::opaque::Opaque;
use core::ffi::c_void;
use core::marker::PhantomData;
#[cfg(feature = "alloc")]
use core::ptr;

/// # Safety
/// Invoke the callback synchronously, at most once per entry in native
/// iteration order, with element addresses valid for the original borrow.
#[doc(hidden)]
pub unsafe trait NativeVisit<Tag> {
    unsafe fn __visit(
        &self,
        ctx: *mut c_void,
        visit: unsafe extern "C" fn(*mut c_void, *const c_void, *const c_void),
    );
}

unsafe fn visit_entries<'a, Tag, M: NativeVisit<Tag>, K: 'a, V: 'a, F: FnMut(&'a K, &'a V)>(
    map: &'a M,
    mut f: F,
) {
    unsafe extern "C" fn call<'a, K: 'a, V: 'a, F: FnMut(&'a K, &'a V)>(
        ctx: *mut c_void,
        k: *const c_void,
        v: *const c_void,
    ) {
        // SAFETY: the iterator keeps both objects alive for the map borrow.
        unsafe {
            (&mut *ctx.cast::<F>())(&*k.cast::<K>(), &*v.cast::<V>());
        }
    }
    // SAFETY: the callback is synchronous and has exclusive access to f.
    unsafe {
        map.__visit(core::ptr::from_mut(&mut f).cast(), call::<K, V, F>);
    }
}

/// Witness used to check an imported Rust collection implementation.
#[doc(hidden)]
pub trait RustRead<Tag> {}

/// # Safety
/// The implementation must correspond to this exact native specialization.
/// Its measurement and every projected address must be valid throughout the
/// Rust borrow. A missing element or inactive branch must return null.
#[doc(hidden)]
pub unsafe trait NativeRead<Tag> {
    fn __measure(&self) -> usize;
    unsafe fn __project(&self, index: usize, field: usize) -> *const c_void;
}

/// # Safety
/// Use the exact native key and element types. Translate exceptions before
/// returning and never invalidate existing borrows during lookup or reentry.
#[cfg(feature = "alloc")]
#[doc(hidden)]
pub unsafe trait Lookup<Tag> {
    unsafe fn __lookup(&self, key: *const c_void) -> Result<*const c_void, crate::Exception>;
}

macro_rules! native_map {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[repr(C)]
        pub struct $name<K, V> {
            _opaque: Opaque,
            _types: PhantomData<(K, V)>,
        }
        impl<K, V> $name<K, V> {
            /// Returns the current number of entries.
            pub fn len<Tag>(&self) -> usize
            where
                Self: NativeRead<Tag>,
            {
                self.__measure()
            }
            /// Returns whether this map has no entries.
            pub fn is_empty<Tag>(&self) -> bool
            where
                Self: NativeRead<Tag>,
            {
                self.len() == 0
            }
            /// Visits the entries in one pass, in native order. A panic in
            /// the visitor aborts, as for any non-unwinding FFI callback.
            pub fn for_each<'a, Tag>(&'a self, f: impl FnMut(&'a K, &'a V))
            where
                Self: NativeVisit<Tag>,
            {
                // SAFETY: the specialization fixes both projected types.
                unsafe {
                    visit_entries(self, f);
                }
            }
            /// Borrows one entry in native iteration order. Takes linear time.
            pub fn entry<Tag>(&self, index: usize) -> Option<(&K, &V)>
            where
                Self: NativeRead<Tag>,
            {
                // SAFETY: the generated projections check bounds and preserve
                // the key and mapped object at this position under shared access.
                unsafe {
                    let key = self.__project(index, 0).cast::<K>().as_ref()?;
                    let value = self.__project(index, 1).cast::<V>().as_ref()?;
                    Some((key, value))
                }
            }
            /// Native lookup, enabled by an explicit bridge `impl`. Foreign
            /// comparison, equality and hash callbacks can run arbitrary code.
            ///
            /// # Safety
            /// All callbacks, including reentrant calls, must preserve this
            /// map, its elements, the key, and all outstanding Rust borrows.
            #[cfg(feature = "alloc")]
            pub unsafe fn try_get<Tag>(&self, key: &K) -> Result<Option<&V>, crate::Exception>
            where
                Self: Lookup<Tag>,
            {
                // SAFETY: the caller guarantees the lookup cannot invalidate borrows.
                unsafe {
                    Ok(self
                        .__lookup(ptr::from_ref(key).cast())?
                        .cast::<V>()
                        .as_ref())
                }
            }
        }
    };
}
native_map!(CxxMap, "Opaque default-comparator C++ `std::map<K, V>`.");
native_map!(
    CxxUnorderedMap,
    "Opaque C++ `std::unordered_map<K, V>` with native hash and equality."
);

/// # Safety
/// `Field` must be the concrete type of the I-th component. The matching
/// `NativeRead` implementation must return null for inactive alternatives.
#[doc(hidden)]
pub unsafe trait NativeField<Tag, const I: usize>: NativeRead<Tag> {
    type Field;
}

macro_rules! opaque_native {
    ($name:ident<$($t:ident),+>, $doc:literal) => {
        #[doc = $doc]
        #[repr(C)]
        pub struct $name<$($t),+> {
            _opaque: Opaque,
            _types: PhantomData<($($t,)+)>,
        }
    };
}

macro_rules! sequence_read {
    () => {
        /// Returns the number of elements.
        pub fn len<Tag>(&self) -> usize
        where
            Self: NativeRead<Tag>,
        {
            self.__measure()
        }
        /// Whether the sequence is empty.
        pub fn is_empty<Tag>(&self) -> bool
        where
            Self: NativeRead<Tag>,
        {
            self.len() == 0
        }
        /// Borrows an element in native order. This takes linear time for
        /// associative containers and linked lists.
        pub fn get<Tag>(&self, index: usize) -> Option<&T>
        where
            Self: NativeRead<Tag>,
        {
            // SAFETY: the shim checks bounds before taking the address.
            unsafe { self.__project(index, 0).cast::<T>().as_ref() }
        }
        /// Synchronous single-pass traversal. A panic in the visitor aborts.
        pub fn for_each<'a, Tag>(&'a self, mut f: impl FnMut(&'a T))
        where
            Self: NativeVisit<Tag>,
        {
            // SAFETY: both callback pointers refer to the same element.
            unsafe {
                visit_entries(self, |k: &'a T, _: &'a T| f(k));
            }
        }
    };
}

macro_rules! native_set {
    ($name:ident, $doc:literal) => {
        opaque_native!($name<T>, $doc);
        impl<T> $name<T> {
            sequence_read!();
            /// Borrows the matching element. Requires an explicit bridge impl.
            ///
            /// # Safety
            /// Comparison, equality and hashing, including any reentrant calls,
            /// must respect outstanding borrows and preserve the set and key.
            #[cfg(feature = "alloc")]
            pub unsafe fn try_get<Tag>(&self, key: &T) -> Result<Option<&T>, crate::Exception>
            where
                Self: Lookup<Tag>,
            {
                // SAFETY: the caller upholds the callback contract.
                unsafe {
                    Ok(self
                        .__lookup(ptr::from_ref(key).cast())?
                        .cast::<T>()
                        .as_ref())
                }
            }
        }
    };
}
native_set!(CxxSet, "Opaque C++ `std::set<T>`.");
native_set!(CxxUnorderedSet, "Opaque C++ `std::unordered_set<T>`.");

/// Opaque C++ `std::array<T, N>`. Only C++ computes element addresses.
#[repr(C)]
pub struct CxxArray<T, const N: usize> {
    _opaque: Opaque,
    _types: PhantomData<T>,
}
impl<T, const N: usize> CxxArray<T, N> {
    /// Returns the declared extent.
    pub const fn len(&self) -> usize {
        N
    }
    /// Whether the extent is zero.
    pub const fn is_empty(&self) -> bool {
        N == 0
    }
    /// Borrows an element, including elements with opaque layout.
    pub fn get<Tag>(&self, index: usize) -> Option<&T>
    where
        Self: NativeRead<Tag>,
    {
        // SAFETY: C++ verifies the index against the actual extent.
        unsafe { self.__project(index, 0).cast::<T>().as_ref() }
    }
}

opaque_native!(CxxPair<A, B>, "Opaque C++ `std::pair<A, B>`.");
impl<A, B> CxxPair<A, B> {
    /// Borrows the first component.
    pub fn first<Tag>(&self) -> &A
    where
        Self: NativeRead<Tag>,
    {
        // SAFETY: the first member is always present.
        unsafe { &*self.__project(0, 0).cast() }
    }
    /// Borrows the second component.
    pub fn second<Tag>(&self) -> &B
    where
        Self: NativeRead<Tag>,
    {
        // SAFETY: the second member is always present.
        unsafe { &*self.__project(0, 1).cast() }
    }
}
opaque_native!(
    CxxTuple<Fields>,
    "Opaque C++ tuple. Rust's type tuple records the component types."
);
opaque_native!(
    CxxVariant<Fields>,
    "Opaque C++17 variant with index-based access, including repeated types."
);
impl<Fields> CxxTuple<Fields> {
    /// Borrows field `I`. Use `tuple.get::<0, _>()` for the first field.
    pub fn get<const I: usize, Tag>(&self) -> &<Self as NativeField<Tag, I>>::Field
    where
        Self: NativeField<Tag, I>,
    {
        // SAFETY: only valid field indices have an implementation.
        unsafe { &*self.__project(0, I).cast() }
    }
}
impl<Fields> CxxVariant<Fields> {
    /// Returns the active index or `None` if valueless by exception.
    pub fn index<Tag>(&self) -> Option<usize>
    where
        Self: NativeRead<Tag>,
    {
        let i = self.__measure();
        (i != usize::MAX).then_some(i)
    }
    /// Borrows alternative `I` if active, using C++ `std::get_if<I>`.
    pub fn get<const I: usize, Tag>(&self) -> Option<&<Self as NativeField<Tag, I>>::Field>
    where
        Self: NativeField<Tag, I>,
    {
        // SAFETY: the shim checks the tag before returning the address.
        unsafe {
            self.__project(0, I)
                .cast::<<Self as NativeField<Tag, I>>::Field>()
                .as_ref()
        }
    }
}

opaque_native!(
    CxxDeque<T>,
    "Opaque C++ `std::deque<T>` with indexed access."
);
impl<T> CxxDeque<T> {
    sequence_read!();
}
opaque_native!(
    CxxList<T>,
    "Opaque C++ `std::list<T>` with linear indexed access."
);
impl<T> CxxList<T> {
    sequence_read!();
}

opaque_native!(CxxExpected<T, E>, "Opaque C++23 `std::expected<T, E>`.");
impl<T, E> CxxExpected<T, E> {
    /// Whether the expected object holds a value.
    pub fn has_value<Tag>(&self) -> bool
    where
        Self: NativeRead<Tag>,
    {
        self.__measure() != 0
    }

    /// Borrows the active alternative without calling the throwing `value()`.
    pub fn as_ref<Tag>(&self) -> Result<&T, &E>
    where
        Self: NativeRead<Tag>,
    {
        // SAFETY: exactly one alternative is live throughout this borrow.
        unsafe {
            if let Some(value) = self.__project(0, 0).cast::<T>().as_ref() {
                Ok(value)
            } else {
                Err(&*self.__project(0, 1).cast::<E>())
            }
        }
    }
}
