#pragma once
#include "rust/cxx_codec.h"
#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <memory>
#include <optional>
#include <stdexcept>
#include <string>
#include <type_traits>
#include <utility>
#include <vector>

namespace container_codec {

template <typename T>
using List = rust::codec::Vector<rust::codec::Identity<T>>;
using Flags = List<bool>;
using Numbers =
    rust::codec::Optional<rust::codec::Optional<List<std::int32_t>>>;

inline std::vector<bool> flip_flags(std::vector<bool> flags) {
  flags.flip();
  return flags;
}

using Rows = std::optional<std::optional<std::vector<std::int32_t>>>;
inline Rows reverse_numbers(Rows values) {
  if (values && *values) {
    auto &row = **values;
    std::reverse(row.begin(), row.end());
  }
  return values;
}

// A move-only native element. Count every object, including moved-from objects,
// so that an exception in either direction must unwind the whole prefix.
struct Tracked {
  inline static thread_local std::size_t live = 0;
  inline static thread_local std::size_t drops = 0;
  std::string text;

  explicit Tracked(std::string value) noexcept : text(std::move(value)) {
    ++live;
  }
  Tracked(Tracked &&other) noexcept : Tracked(std::move(other.text)) {}
  ~Tracked() noexcept {
    --live;
    ++drops;
  }
};

} // namespace container_codec

template <>
struct rust::codec::IsOwnedNative<container_codec::Tracked> : std::true_type {};

namespace container_codec {

struct Text {
  using Native = Tracked;
  using Repr = rust::String;

  static Native lift(Repr value) {
    Native item(static_cast<std::string>(value));
    if (item.text == "fail lift") {
      throw std::runtime_error("element lift failed");
    }
    return item;
  }

  static Repr lower(Native item) {
    if (item.text == "fail lower") {
      throw std::runtime_error("element lower failed");
    }
    return Repr(item.text);
  }
};

using Texts = rust::codec::Vector<Text>;
inline thread_local std::size_t calls = 0;
inline std::vector<Tracked> echo_texts(std::vector<Tracked> values) {
  ++calls;
  return values;
}
inline std::size_t target_calls() noexcept { return calls; }
inline std::size_t live_elements() noexcept { return Tracked::live; }
inline std::size_t dropped_elements() noexcept { return Tracked::drops; }

// The native API takes and returns the entire nested container by value.
// Only the bridge uses unique_ptr. No Rust Vec contains an optional or a box.
using Nested = std::vector<std::optional<std::vector<Tracked>>>;
using NestedValue = rust::codec::UniqueValue<Nested>;
static_assert(!std::is_copy_constructible_v<Tracked>);

inline Nested make_nested(bool empty) {
  if (empty) {
    return {};
  }
  Nested rows(3);
  rows[1].emplace();
  rows[2].emplace().emplace_back("before");
  return rows;
}

inline Nested edit_nested(Nested rows, bool fail) {
  ++calls;
  for (auto &row : rows) {
    if (row) {
      for (auto &item : *row) {
        item.text.push_back('!');
      }
    }
  }
  if (fail) {
    throw std::runtime_error("nested target failed");
  }
  return rows;
}

inline const std::string &tracked_text(const Tracked &item) noexcept {
  return item.text;
}

} // namespace container_codec
