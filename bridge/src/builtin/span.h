#pragma once
#include <cstddef>
#include <type_traits>

namespace rust {
inline namespace cxxbridge1 {
namespace repr {
struct Span final {
  const void *data;
  ::std::size_t len;
};
struct MutableSpan final {
  void *data;
  ::std::size_t len;
};

template <typename T>
inline typename ::std::conditional<::std::is_const<T>::value, Span,
                                   MutableSpan>::type
from_view(::std::span<T> v) noexcept {
  return {v.data(), v.size()};
}

template <typename T>
inline ::std::span<const T> to_span(Span v) noexcept {
  if (!v.data) {
    return {};
  }
  return {static_cast<const T *>(v.data), v.len};
}

template <typename T>
inline ::std::span<T> to_span(MutableSpan v) noexcept {
  if (!v.data) {
    return {};
  }
  return {static_cast<T *>(v.data), v.len};
}
} // namespace repr
} // namespace cxxbridge1
} // namespace rust
