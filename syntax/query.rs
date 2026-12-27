use crate::syntax::{Array, NamedType, Ptr, Ref, Type};

#[derive(Copy, Clone)]
pub(crate) enum TypeQuery<'a> {
    Ident(&'a NamedType),
    Apply,
    RustBox,
    RustVec,
    UniquePtr,
    SharedPtr,
    WeakPtr,
    NativeRef,
    Ref(&'a Ref),
    Ptr(&'a Ptr),
    Str,
    CxxVector,
    CxxOptional,
    Fn,
    Void,
    SliceRef,
    Array(&'a Array),
}

impl<'a> From<&'a NamedType> for TypeQuery<'a> {
    fn from(query: &'a NamedType) -> Self {
        TypeQuery::Ident(query)
    }
}

impl<'a> From<&'a Type> for TypeQuery<'a> {
    fn from(query: &'a Type) -> Self {
        match query {
            Type::Ident(query) => TypeQuery::Ident(query),
            Type::Apply(_) => TypeQuery::Apply,
            Type::RustBox(_) => TypeQuery::RustBox,
            Type::RustVec(_) => TypeQuery::RustVec,
            Type::UniquePtr(_) => TypeQuery::UniquePtr,
            Type::SharedPtr(_) => TypeQuery::SharedPtr,
            Type::WeakPtr(_) => TypeQuery::WeakPtr,
            Type::NativeRef(_) => TypeQuery::NativeRef,
            Type::Ref(query) => TypeQuery::Ref(query),
            Type::Ptr(query) => TypeQuery::Ptr(query),
            Type::Str(_) => TypeQuery::Str,
            Type::CxxVector(_) => TypeQuery::CxxVector,
            Type::CxxOptional(_) => TypeQuery::CxxOptional,
            Type::Fn(_) => TypeQuery::Fn,
            Type::Void(_) => TypeQuery::Void,
            Type::Span(_) | Type::SliceRef(_) => TypeQuery::SliceRef,
            Type::Array(query) => TypeQuery::Array(query),
        }
    }
}
