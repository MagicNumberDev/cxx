#pragma once
#include <cstddef>
#include <string_view>

namespace rust {
inline namespace cxxbridge1 {
namespace repr {
struct StringView final {
  const void *data;
  ::std::size_t len;
};

template <typename C>
inline StringView from_view(::std::basic_string_view<C> v) noexcept {
  return {v.data(), v.size()};
}

template <typename C>
inline ::std::basic_string_view<C> to_view(StringView v) noexcept {
  return v.data ? ::std::basic_string_view<C>(static_cast<const C *>(v.data), v.len)
                : ::std::basic_string_view<C>();
}
} // namespace repr
} // namespace cxxbridge1
} // namespace rust
