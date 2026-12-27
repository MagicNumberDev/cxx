#pragma once
#include "rust/cxx.h"
#include <memory>
#include <optional>
#include <stdexcept>

namespace values {
struct Probe;
using Nested = rust::Option<rust::Option<std::int32_t>>;
using Text = rust::Option<rust::String>;
using Owned = rust::Option<rust::Box<Probe>>;
using NestedOwned = rust::Option<Owned>;
using Owner = rust::Option<std::unique_ptr<std::u16string>>;
Nested rust_nested(Nested) noexcept;
Text rust_text(Text);
Owned rust_owned(Owned) noexcept;
NestedOwned rust_nested_owned(NestedOwned) noexcept;
inline Nested nested(Nested v) noexcept { return rust_nested(std::move(v)); }
inline rust::Option<std::int32_t> some(std::int32_t v) noexcept {
  return rust::Option<std::int32_t>(v);
}
inline rust::Option<rust::Vec<std::uint8_t>>
bytes(rust::Option<rust::Vec<std::uint8_t>> v) noexcept { return v; }
inline Text text(Text v) { return rust_text(std::move(v)); }
inline Owned owned(Owned v, bool fail) {
  Owned returned = rust_owned(std::move(v));
  if (fail) {
    throw std::invalid_argument("aborted");
  }
  return returned;
}
inline NestedOwned nested_owned(NestedOwned v, bool fail) {
  NestedOwned returned = rust_nested_owned(std::move(v));
  if (fail) {
    throw std::invalid_argument("nested aborted");
  }
  return returned;
}
inline Owner owner(Owner v) noexcept { return v; }
inline const std::optional<std::int32_t> &native() {
  static const std::optional<std::int32_t> value(3);
  return value;
}
} // namespace values
