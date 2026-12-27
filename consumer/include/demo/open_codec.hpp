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

namespace open_codec {
struct Stats;
Stats take_stats() noexcept;
void fail_next_allocation() noexcept;

namespace model {
// Count object lifetimes separately from ownership of the logical payload.
// Allocations are intercepted only for an individually owned Parcel.
struct Parcel final {
  explicit Parcel(std::int32_t id) noexcept;
  Parcel(Parcel &&other) noexcept;
  ~Parcel() noexcept;
  static void *operator new(std::size_t size) noexcept;
  static void operator delete(void *ptr) noexcept;

  std::int32_t id;
  bool owns = true;
};
static_assert(!std::is_default_constructible_v<Parcel> &&
              !std::is_copy_constructible_v<Parcel> &&
              !std::is_move_assignable_v<Parcel> &&
              std::is_nothrow_move_constructible_v<Parcel>);
} // namespace model
} // namespace open_codec

// Parcel owns only scalar state. Moving it invalidates no external storage.
template <>
struct rust::codec::IsOwnedNative<open_codec::model::Parcel> : std::true_type {
};

namespace open_codec {
using model::Parcel;
using Slot = std::optional<Parcel>;
inline std::int32_t number(const Parcel &item) noexcept { return item.id; }
inline Slot make_item(std::int32_t id) { return Slot(std::in_place, id); }
Slot pass_item(Slot item, bool fail);
inline Slot pack(Slot item) { return item; }
inline Slot unpack(Slot item) { return item; }
inline std::optional<Slot> nested(std::optional<Slot> item) { return item; }

inline std::vector<Slot> make_rows(bool empty) {
  if (empty) {
    return {};
  }
  std::vector<Slot> rows(2);
  rows[1].emplace(37);
  return rows;
}
inline std::vector<Slot> pass_rows(std::vector<Slot> rows) { return rows; }

// A plain user codec works directly and as the element of a built-in codec.
struct Checked {
  using Native = Parcel;
  using Repr = std::int32_t;
  static Native lift(Repr id) {
    if (id == -1) {
      throw std::invalid_argument("parcel lift");
    }
    return Parcel(id);
  }
  static Repr lower(Native item) {
    if (item.id == -2) {
      throw std::invalid_argument("parcel lower");
    }
    return item.id;
  }
};
inline Parcel checked(Parcel item) { return item; }
std::vector<Parcel> batch(std::vector<Parcel> items,
                          std::unique_ptr<Parcel> tail);

// Share an immovable object by transferring only its handle.
template <typename T>
struct Fixed {
  explicit Fixed(T value) : value(value) {}
  Fixed(const Fixed &) = delete;
  Fixed(Fixed &&) = delete;
  T value;
};
template <typename T>
struct Envelope {
  T value;
};
template <typename T>
struct Share {
  using Repr = std::shared_ptr<T>;
  using Native = Envelope<Repr>;
  static Native lift(Repr ptr) {
    if (!ptr) {
      throw std::invalid_argument("missing shared value");
    }
    return {std::move(ptr)};
  }
  static Repr lower(Native handle) { return std::move(handle.value); }
};
using Key = Fixed<std::int32_t>;
inline Envelope<std::shared_ptr<Key>> make_key(std::int32_t id) {
  return {std::make_shared<Key>(id)};
}
inline std::int32_t read_key(Envelope<std::shared_ptr<Key>> key) {
  return key.value->value;
}
inline Envelope<std::shared_ptr<std::string>> make_text() {
  return {std::make_shared<std::string>("a\0b", 3)};
}
inline std::size_t text_size(Envelope<std::shared_ptr<std::string>> text) {
  return text.value->size();
}

// This adapter delegates both directions to the supplied codec, including
// composite codecs whose representations have no native container layout.
template <typename C>
struct Wrap {
  using Native = Envelope<typename C::Native>;
  using Repr = typename C::Repr;
  static Native lift(Repr value) { return {C::lift(std::move(value))}; }
  static Repr lower(Native item) { return C::lower(std::move(item.value)); }
};
using Numbers = Envelope<std::optional<std::vector<std::int32_t>>>;
inline Numbers reverse_numbers(Numbers numbers) {
  if (numbers.value) {
    std::reverse(numbers.value->begin(), numbers.value->end());
  }
  return numbers;
}

// Deliberately omit the unused directions, even when nested in adapters.
template <typename T>
struct Decode {
  static_assert(std::is_unsigned_v<T>);
  using Native = bool;
  using Repr = T;
  static Native lift(Repr code) noexcept { return code != 0; }
};
template <typename T>
struct Encode {
  static_assert(std::is_unsigned_v<T>);
  using Native = bool;
  using Repr = T;
  static Repr lower(Native flag) noexcept { return static_cast<Repr>(flag); }
};
inline bool invert(bool flag) noexcept { return !flag; }
inline std::optional<std::vector<bool>>
flags(std::optional<std::vector<bool>> values) {
  return values;
}
} // namespace open_codec
