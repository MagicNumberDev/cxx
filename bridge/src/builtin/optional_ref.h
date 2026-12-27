#pragma once
#include <memory>

namespace rust {
inline namespace cxxbridge1 {
namespace repr {

template <typename T>
inline T *from_optional_ref(::std::optional<T &> value) noexcept {
  return value ? ::std::addressof(*value) : nullptr;
}

template <typename T>
inline ::std::optional<T &> to_optional_ref(T *ptr) noexcept {
  if (ptr) {
    return ::std::optional<T &>(*ptr);
  }
  return ::std::nullopt;
}
} // namespace repr
} // namespace cxxbridge1
} // namespace rust
