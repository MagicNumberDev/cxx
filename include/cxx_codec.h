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

// Include "rust/cxx_codec.h" in the header named by include! and give the
// composition a name for #[cxx_arg] and #[cxx_return]. For example, a function
// taking and returning std::optional<std::vector<std::int32_t>> can use
//   using Numbers = rust::codec::Optional<
//       rust::codec::Vector<rust::codec::Identity<std::int32_t>>>;
// with Option<Vec<i32>> as its argument and Result<Option<Vec<i32>>> as its
// return type. Each conversion consumes its input and may throw.
namespace rust {
inline namespace cxxbridge1 {
namespace codec {
namespace detail {

template <typename T, typename... Values>
inline constexpr bool one_of = (std::is_same_v<T, Values> || ...);

// These bridge values can be moved out of a Rust Vec without invalidating
// any slot that Rust will drop. Moving rust::String reinitializes the source
// as an empty Rust String. A noexcept move alone is insufficient (e.g. Box).
template <typename T>
inline constexpr bool is_leaf =
    one_of<T, bool, char, u8, u16, u32, u64, usize, i8, i16, i32, i64, isize,
           f32, f64, String>;

template <typename T>
struct is_repr : std::bool_constant<is_leaf<T>> {};
template <typename T>
struct is_repr<Option<T>> : is_repr<T> {};
template <typename T>
struct is_repr<Vec<T>> : std::bool_constant<is_leaf<T>> {};

} // namespace detail

// Specialize only for an owning native leaf that stays valid when moved to a
// new address and after the source is destroyed. Never opt in a view. Custom
// codecs must preserve this invariant in both directions.
template <typename T>
struct IsOwnedNative
    : std::bool_constant<detail::is_leaf<T> || std::is_same_v<T, std::string>> {
};

namespace detail {
// A vector's noexcept move and destructor say nothing about the operations on
// its elements. Check each level, including the leaves of nested containers.
template <typename T>
struct Transferable
    : std::bool_constant<IsOwnedNative<T>::value &&
                         std::is_nothrow_move_constructible_v<T> &&
                         std::is_nothrow_destructible_v<T>> {};
} // namespace detail

template <typename T>
struct IsOwnedNative<std::optional<T>> : detail::Transferable<T> {};
template <typename T>
struct IsOwnedNative<std::vector<T>> : detail::Transferable<T> {};

namespace detail {
template <typename T>
struct CheckNative {
  static_assert(Transferable<T>::value,
                "Native must own its data and support nonthrowing moves and "
                "destruction at every level");
};

template <typename Element>
struct CheckElement : CheckNative<typename Element::Native> {
  using N = typename Element::Native;
  using R = typename Element::Repr;
  static_assert(is_repr<R>::value, "unsupported element Repr");
  static_assert(std::is_nothrow_move_constructible_v<R> &&
                    std::is_nothrow_destructible_v<R>,
                "Repr requires nonthrowing moves and destruction");
  static_assert(std::is_convertible_v<decltype(&Element::lift), N (*)(R)>,
                "element lift must be Native(Repr)");
  static_assert(std::is_convertible_v<decltype(&Element::lower), R (*)(N)>,
                "element lower must be Repr(Native)");
};
} // namespace detail

template <typename T>
struct Identity {
  static_assert(detail::is_leaf<T>, "Identity requires an owned bridge leaf");
  using Native = T;
  using Repr = T;
  static Native lift(Repr value) noexcept { return value; }
  static Repr lower(Native value) noexcept { return value; }
};

template <typename Element>
struct Optional : private detail::CheckElement<Element> {
  using Native = std::optional<typename Element::Native>;
  using Repr = rust::Option<typename Element::Repr>;

  static Native lift(Repr value) {
    if (auto *item = value.as_mut()) {
      // In-place construction keeps an engaged outer optional even when the
      // lifted element is itself an empty optional.
      return Native(std::in_place, Element::lift(std::move(*item)));
    }
    return std::nullopt;
  }

  static Repr lower(Native value) {
    if (value) {
      return Repr(Element::lower(std::move(*value)));
    }
    return Repr();
  }
};

template <typename Element>
struct Vector : private detail::CheckElement<Element> {
  // The bridge has no Vec<Option<T>> or Vec<Vec<T>> element layout. Keep
  // containers outside Vec, or use a codec with a supported leaf Repr.
  static_assert(detail::is_leaf<typename Element::Repr>,
                "Vector requires a Rust Vec element safe to move and drop");
  using Native = std::vector<typename Element::Native>;
  using Repr = rust::Vec<typename Element::Repr>;

  static Native lift(Repr value) {
    Native out;
    out.reserve(value.size());
    for (auto &item : value) {
      out.push_back(Element::lift(std::move(item)));
    }
    return out;
  }

  static Repr lower(Native value) {
    Repr out;
    out.reserve(value.size());
    // auto&& also accepts std::vector<bool>'s proxy references.
    for (auto &&item : value) {
      out.push_back(Element::lower(std::move(item)));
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
    auto owner = std::make_unique<Native>(std::move(value));
    // A class-specific nonthrowing allocation function can return null.
    if (!owner) {
      throw std::bad_alloc();
    }
    return owner;
  }
};

} // namespace codec
} // namespace cxxbridge1
} // namespace rust
