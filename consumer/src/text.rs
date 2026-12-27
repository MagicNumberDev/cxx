#[cxx::bridge(namespace = "text")]
mod ffi {
    unsafe extern "C++" {
        include!("demo/text.hpp");
        #[cfg(feature = "unicode20")]
        fn head(v: CxxSpan<&[i32]>) -> CxxSpan<&[i32]>;
        #[cfg(feature = "unicode20")]
        fn update<'a>(v: CxxSpan<&'a mut [i32]>) -> Result<CxxSpan<&'a mut [i32]>>;
        fn own16(s: CxxU16StringView<'_>) -> Result<UniquePtr<CxxU16String>>;
        fn borrow16<'a>(s: &'a CxxBasicString<CxxChar16>) -> CxxU16StringView<'a>;
        fn texts() -> &'static CxxVector<CxxOptional<CxxU32String>>;
        fn shared_wide() -> Result<SharedPtr<CxxWString>>;
        #[cfg(feature = "unicode20")]
        fn own8() -> Result<UniquePtr<CxxU8String>>;
        fn roundtrip<'a>(value: CxxStringView<'a>) -> CxxStringView<'a>;
        fn checked<'a>(value: CxxStringView<'a>) -> Result<CxxStringView<'a>>;
        fn empty() -> CxxStringView<'static>;
        fn echo16<'a>(value: CxxBasicStringView<'a, CxxChar16>) -> CxxU16StringView<'a>;
        fn echo32<'a>(value: CxxU32StringView<'a>) -> CxxU32StringView<'a>;
        fn echo_wide(value: CxxWStringView<'_>) -> CxxWStringView<'_>;
        #[cfg(feature = "unicode20")]
        fn echo8<'a>(value: CxxU8StringView<'a>) -> CxxU8StringView<'a>;
        #[cxx_name = "select"]
        fn number(c: u16) -> u16;
        #[cxx_name = "select"]
        fn unit16(c: CxxChar16) -> CxxChar16;
        #[cxx_name = "select"]
        fn unit32(c: CxxChar32) -> CxxChar32;
        #[cxx_name = "select"]
        fn wide(c: CxxWChar) -> CxxWChar;
        #[cfg(feature = "unicode20")]
        #[cxx_name = "select"]
        fn unit8(c: CxxChar8) -> CxxChar8;
        fn units() -> &'static CxxVector<CxxOptional<CxxChar16>>;
    }

    extern "Rust" {
        #[cfg(feature = "unicode20")]
        fn rust_span(v: CxxSpan<&mut [i32]>) -> CxxSpan<&mut [i32]>;
        fn rust_echo(value: CxxStringView<'_>) -> CxxStringView<'_>;
        fn rust_checked(value: CxxStringView<'_>) -> Result<CxxStringView<'_>>;
    }
}

#[cfg(feature = "unicode20")]
fn rust_span(mut v: cxx::CxxSpan<&mut [i32]>) -> cxx::CxxSpan<&mut [i32]> {
    v[0] += 1;
    v
}

fn rust_echo(value: cxx::CxxStringView<'_>) -> cxx::CxxStringView<'_> {
    value
}

fn rust_checked(value: cxx::CxxStringView<'_>) -> Result<cxx::CxxStringView<'_>, &'static str> {
    if value.to_str().is_err() {
        return Err("invalid UTF-8");
    }
    Ok(value)
}

pub fn exercise() {
    use cxx::{CxxChar16, CxxChar32, CxxWChar};
    assert_eq!(ffi::number(22), 1);
    assert_eq!(ffi::unit16(CxxChar16(22)).0, 22);
    assert_eq!(ffi::unit32(CxxChar32(0x11_0000)).0, 0x11_0000);
    assert_eq!(ffi::wide(CxxWChar(0x8000)).0, 0x8000);
    #[cfg(feature = "unicode20")]
    assert_eq!(ffi::unit8(cxx::CxxChar8(0xff)).0, 0xff);

    let units = ffi::units();
    assert!(units.get(0).unwrap().is_none());
    assert_eq!(units.get(1).unwrap().as_ref(), Some(&CxxChar16(0xd800)));
    assert_eq!(units.get(2).unwrap().as_ref(), Some(&CxxChar16(0)));

    let bytes = [0xff, 0, 42];
    let echoed = ffi::roundtrip(bytes.as_slice().into());
    assert_eq!(echoed.as_bytes().as_ptr(), bytes.as_ptr());
    assert_eq!(echoed.as_bytes(), bytes);
    assert!(echoed.to_str().is_err());
    assert!(ffi::checked(echoed).is_err());
    assert!(ffi::checked("".into()).is_err());
    assert_eq!(ffi::checked("hi".into()).unwrap().to_str(), Ok("hi"));
    assert!(ffi::empty().as_bytes().is_empty());

    let utf16 = [
        CxxChar16(0xd83d),
        CxxChar16(0xde00),
        CxxChar16(0),
        CxxChar16(0xdc00),
    ];
    let v = ffi::echo16(cxx::CxxU16StringView::from_units(&utf16));
    assert_eq!(v.as_ptr(), utf16.as_ptr());
    let empty = ffi::own16(cxx::CxxU16StringView::from_units(&[])).unwrap();
    assert!(empty.is_empty());
    assert!(empty.as_units().is_empty());
    let owner = ffi::own16(v).unwrap();
    let stored: &cxx::CxxBasicString<CxxChar16> = &owner;
    assert_eq!(stored.as_units(), utf16);
    assert_eq!(ffi::borrow16(stored).as_ptr(), stored.as_ptr());
    assert_eq!(stored.as_view().as_units(), utf16);
    let data = ffi::texts();
    assert!(data.get(0).unwrap().is_none());
    let u32text = data.get(1).unwrap().as_ref().unwrap();
    assert_eq!(u32text.as_view().try_to_string().unwrap(), "a\0b");
    let shared = ffi::shared_wide().unwrap();
    assert_eq!(shared.as_units().len(), 4);
    assert_eq!(shared.as_view().as_ptr(), shared.as_ref().unwrap().as_ptr());
    #[cfg(feature = "unicode20")]
    assert_eq!(ffi::own8().unwrap().as_view().to_str(), Ok("bytes"));
    assert_eq!(v.decode_utf16().next().unwrap().unwrap(), '😀');
    assert!(v.try_to_string().is_err());
    assert_eq!(v.to_string_lossy(), "😀\0\u{fffd}");
    let utf32 = [CxxChar32(0x11_0000)];
    let v = ffi::echo32(cxx::CxxU32StringView::from_units(&utf32));
    assert!(v.try_to_string().is_err());
    assert_eq!(v.to_string_lossy(), "\u{fffd}");
    let wide = [CxxWChar(42)];
    assert_eq!(
        ffi::echo_wide(cxx::CxxWStringView::from_units(&wide)).as_units(),
        wide
    );
    #[cfg(feature = "unicode20")]
    {
        let mut data = [3, 5, 11];
        let shared = cxx::CxxSpan::from(&data[..]);
        let first = ffi::head(shared);
        assert_eq!(first.as_ptr(), shared.as_ptr());
        assert_eq!(&*first, &[3]);
        assert!(ffi::head((&[][..]).into()).is_empty());
        let p = data.as_ptr();
        let mut writable = ffi::update((&mut data[..]).into()).unwrap();
        assert_eq!(writable.as_ptr(), p);
        writable[2] *= 2;
        assert_eq!(data, [4, 6, 22]);
        assert!(ffi::update((&mut [][..]).into()).is_err());
        let raw = [cxx::CxxChar8(0xff)];
        assert!(
            ffi::echo8(cxx::CxxU8StringView::from_units(&raw))
                .to_str()
                .is_err()
        );
    }
}
