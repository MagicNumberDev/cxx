#pragma once
#include <cstdint>
#include <optional>
#include <stdexcept>

namespace ref26 {
using Read = std::optional<const std::int32_t &>;
using Write = std::optional<std::int32_t &>;
Read rust_read(Read) noexcept;
Write rust_write(Write) noexcept;
Write rust_checked(Write);
inline Read read(Read v) { return rust_read(v); }
inline Write rebind(Write v, Write other) {
  const auto copy = v;
  v = other;
  if (copy) {
    ++*copy;
  }
  return rust_write(v);
}
inline Write checked(Write v, bool fail) {
  if (fail) {
    throw std::invalid_argument("rejected");
  }
  return rust_checked(v);
}
} // namespace ref26
