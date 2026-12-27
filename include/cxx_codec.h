#pragma once

#if (defined(_MSVC_LANG) && _MSVC_LANG < 201703L) ||                           \
    (!defined(_MSVC_LANG) && __cplusplus < 201703L)
#error "rust/cxx_codec.h requires C++17 or later"
#endif

#include "rust/cxx.h"
#include <memory>
#include <new>
#include <optional>
#include <stdexcept>
#include <string>
#include <type_traits>
#include <utility>
#include <vector>

// Include "rust/cxx_codec.h" in the header named by include! and use the
// composition in #[cxx_arg] or #[cxx_return]. For example, a function
// taking and returning std::optional<std::vector<std::int32_t>> can use
//   using Numbers = rust::codec::Optional<
//       rust::codec::Vector<rust::codec::Identity<std::int32_t>>>;
// with Option<Vec<i32>> as its argument and Result<Option<Vec<i32>>> as its
// return type. Each conversion consumes its input and may throw.
namespace rust {
inline namespace cxxbridge1 {
namespace codec {
namespace detail {

// Closed ABI checks, independent of IsOwnedNative. Each leaf can be moved out
// of a Rust Vec without invalidating the slot Rust will drop. Moving String
// restores an empty Rust String. A noexcept move alone is insufficient (Box).
template <typename T, typename... Values>
using OneOf = std::bool_constant<(std::is_same_v<T, Values> || ...)>;

template <typename T>
using IsLeaf = OneOf<T, bool, char, u8, u16, u32, u64, usize, i8, i16, i32, i64,
                     isize, f32, f64, String>;

// Option may wrap another supported carrier. Vec only accepts leaves. Neither
// has a nested unique_ptr representation in this protocol.
struct ReprCheck {
  template <typename T>
  static constexpr bool accepts(T *) {
    return IsLeaf<T>::value;
  }
  template <typename T>
  static constexpr bool accepts(Vec<T> *) {
    return IsLeaf<T>::value;
  }
  template <typename T>
  static constexpr bool accepts(Option<T> *) {
    return accepts(static_cast<T *>(nullptr));
  }
};

template <typename T>
using IsRepr =
    std::bool_constant<std::is_object_v<T> &&
                       ReprCheck::accepts(
                           static_cast<std::add_pointer_t<T>>(nullptr))>;

} // namespace detail

// Specialize for an owning native leaf only. Moving to a new address must be
// valid, leave a safely destructible source, and keep the destination valid
// after source destruction. Never opt in a view, borrow or pinned object.
// This promise grants no Rust layout or bridge support for the type.
template <typename T>
struct IsOwnedNative : std::bool_constant<detail::IsLeaf<T>::value ||
                                          std::is_same_v<T, std::string>> {};

template <typename T>
struct IsOwnedNative<std::optional<T>>
    : std::bool_constant<IsOwnedNative<T>::value> {};
template <typename T>
struct IsOwnedNative<std::vector<T>>
    : std::bool_constant<IsOwnedNative<T>::value> {};

namespace detail {
// A vector's noexcept move and destructor say nothing about its elements.
// Check both operations independently at each level, even for opted-in leaves.
template <typename T>
struct Transferable {
  static_assert(IsOwnedNative<T>::value,
                "Native must own its data at every level");
  static_assert(std::is_nothrow_destructible_v<T>,
                "Native requires nonthrowing destruction at every level");
  static_assert(std::is_nothrow_move_constructible_v<T>,
                "Native requires nonthrowing move construction at every level");
};

template <typename T>
struct CheckNative : Transferable<T> {};
template <typename T>
struct CheckNative<std::optional<T>> : Transferable<std::optional<T>>,
                                       CheckNative<T> {};
template <typename T>
struct CheckNative<std::vector<T>> : Transferable<std::vector<T>>,
                                     CheckNative<T> {};

// Check only the requested direction. As in the generated bridge, unary +
// accepts both a static function and a static function pointer. Only the
// exact by-value signature (possibly noexcept) is permitted.
template <typename E, typename = void>
inline constexpr bool has_lift = false;
template <typename E>
inline constexpr bool has_lift<E, std::void_t<decltype(+E::lift)>> =
    std::is_convertible_v<decltype(+E::lift),
                          typename E::Native (*)(typename E::Repr)>;

template <typename E, typename = void>
inline constexpr bool has_lower = false;
template <typename E>
inline constexpr bool has_lower<E, std::void_t<decltype(+E::lower)>> =
    std::is_convertible_v<decltype(+E::lower),
                          typename E::Repr (*)(typename E::Native)>;

template <typename Element>
struct CheckElement : CheckNative<typename Element::Native> {
  using N = typename Element::Native;
  using R = typename Element::Repr;
  static_assert(IsRepr<R>::value, "unsupported element Repr");
  static_assert(std::is_nothrow_move_constructible_v<R>,
                "Repr requires nonthrowing move construction");
  static_assert(std::is_nothrow_destructible_v<R>,
                "Repr requires nonthrowing destruction");

  static N lift_element(R &&value) {
    if constexpr (has_lift<Element>) {
      return Element::lift(std::move(value));
    } else {
      static_assert(has_lift<Element>, "element lift must be Native(Repr)");
    }
  }

  static R lower_element(N &&value) {
    if constexpr (has_lower<Element>) {
      return Element::lower(std::move(value));
    } else {
      static_assert(has_lower<Element>, "element lower must be Repr(Native)");
    }
  }
};

// A class-specific nonthrowing allocation function can return null. Never
// confuse failed allocation with an absent optional.
template <typename T>
std::unique_ptr<T> make_owner(T &&value) {
  auto owner = std::make_unique<T>(std::move(value));
  if (!owner) {
    throw std::bad_alloc();
  }
  return owner;
}
} // namespace detail

template <typename T>
struct Identity {
  static_assert(detail::IsLeaf<T>::value,
                "Identity requires an owned bridge leaf");
  using Native = T;
  using Repr = T;
  static Native lift(Repr value) noexcept { return value; }
  static Repr lower(Native value) noexcept { return value; }
};

template <typename Element>
struct Optional : private detail::CheckElement<Element> {
  using Check = detail::CheckElement<Element>;
  using Native = std::optional<typename Element::Native>;
  using Repr = rust::Option<typename Element::Repr>;

  static Native lift(Repr value) {
    if (auto *item = value.as_mut()) {
      // In-place construction keeps an engaged outer optional even when the
      // lifted element is itself an empty optional.
      return Native(std::in_place, Check::lift_element(std::move(*item)));
    }
    return std::nullopt;
  }

  static Repr lower(Native value) {
    if (value) {
      return Repr(Check::lower_element(std::move(*value)));
    }
    return Repr();
  }
};

template <typename Element>
struct Vector : private detail::CheckElement<Element> {
  using Check = detail::CheckElement<Element>;
  // The bridge has no Vec<Option<T>> or Vec<Vec<T>> element layout. Keep
  // containers outside Vec, or use a codec with a supported leaf Repr.
  static_assert(detail::IsLeaf<typename Element::Repr>::value,
                "Vector requires a Rust Vec element safe to move and drop");
  using Native = std::vector<typename Element::Native>;
  using Repr = rust::Vec<typename Element::Repr>;

  static Native lift(Repr value) {
    Native out;
    out.reserve(value.size());
    for (auto &item : value) {
      out.push_back(Check::lift_element(std::move(item)));
    }
    return out;
  }

  static Repr lower(Native value) {
    Repr out;
    out.reserve(value.size());
    // auto&& also accepts std::vector<bool>'s proxy references.
    for (auto &&item : value) {
      out.push_back(Check::lower_element(std::move(item)));
    }
    return out;
  }
};

// For a native value with no Rust element layout, move the whole object across
// the call through its owning UniquePtr. For example, use
//   using Rows = rust::codec::UniqueValue<std::vector<std::optional<std::int32_t>>>;
// with UniquePtr<CxxVector<CxxOptional<i32>>> and Result<...>. The bridge must
// support ownership of the exact type. No alias or pin may depend on the old
// object's address. A null handle is an error even for an empty container.
template <typename T>
struct UniqueValue : private detail::CheckNative<T> {
  using Native = T;
  using Repr = std::unique_ptr<Native>;

  static Native lift(Repr value) {
    if (!value) {
      throw std::invalid_argument("UniqueValue requires a non-null owner");
    }
    return std::move(*value);
  }

  static Repr lower(Native value) {
    return detail::make_owner(std::move(value));
  }
};

// Same ownership and address requirements as UniqueValue. Here a null handle
// encodes only the outer nullopt. For T = std::optional<U>, a non-null owner
// of an empty T is Some(None). UniqueValue<T> instead requires a non-null
// owner even for an empty T and has no extra optional layer.
template <typename T>
struct OptionalOwned : private detail::CheckNative<std::optional<T>> {
  using Native = std::optional<T>;
  using Repr = std::unique_ptr<T>;

  static Native lift(Repr value) {
    if (!value) {
      return std::nullopt;
    }
    return Native(std::in_place, std::move(*value));
  }

  static Repr lower(Native value) {
    if (!value) {
      return nullptr;
    }
    return detail::make_owner(std::move(*value));
  }
};

} // namespace codec
} // namespace cxxbridge1
} // namespace rust
