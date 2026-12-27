#pragma once
#include "rust/cxx.h"
#include <array>
#include <cstddef>
#include <cstdint>
#include <deque>
#include <list>
#include <memory>

namespace sequences {

struct Stable {
  explicit Stable(std::int32_t v) : n(v) {}
  Stable(const Stable &) = delete;
  Stable(Stable &&) = delete;
  Stable &operator=(const Stable &) = delete;
  Stable &operator=(Stable &&) = delete;
  const Stable *operator&() const = delete;
  std::int32_t id() const { return n; }
  std::int32_t n;
};

struct Sequences {
  std::list<Stable> stable;
  std::list<Stable> empty_stable;
  std::deque<std::list<std::int64_t>> nested;
  std::deque<std::list<std::int64_t>> empty_nested;

  Sequences() {
    stable.emplace_back(41);
    stable.emplace_back(42);
    stable.emplace_back(43);
    for (std::int64_t value = 0; value < std::int64_t{520}; ++value) {
      nested.emplace_back();
      nested.back().push_back(value);
    }
    for (std::size_t i = 0; i < std::size_t{518}; ++i) {
      nested.pop_front();
    }
    nested.emplace_back();
    nested.emplace_back();
    nested.back().push_back(7001);
    nested.back().push_back(7002);
  }
};

inline std::unique_ptr<Sequences> sequences() {
  return std::make_unique<Sequences>();
}

inline const std::list<Stable> &stable(const Sequences &s, bool empty) {
  return empty ? s.empty_stable : s.stable;
}

inline const std::deque<std::list<std::int64_t>> &
nested(const Sequences &s, bool empty) {
  return empty ? s.empty_nested : s.nested;
}

inline const Stable *stable_address(const Sequences &s, std::size_t index) {
  const auto &values = stable(s, false);
  if (index >= values.size()) {
    return nullptr;
  }
  auto it = values.begin();
  for (; index != 0; --index) {
    ++it;
  }
  return std::addressof(*it);
}

inline const std::int64_t *nested_value(const Sequences &s, std::size_t outer,
                                        std::size_t inner) {
  const auto &rows = nested(s, false);
  if (outer >= rows.size()) {
    return nullptr;
  }
  auto row = rows.begin();
  for (; outer != 0; --outer) {
    ++row;
  }
  if (inner >= row->size()) {
    return nullptr;
  }
  auto value = row->begin();
  for (; inner != 0; --inner) {
    ++value;
  }
  return std::addressof(*value);
}

inline bool check_rust_deque(const rust::VecDeque<std::uint64_t> &values,
                             bool empty) {
  const std::size_t size = values.size();
  if (empty) {
    std::size_t visits = 0;
    values.for_each([&](const std::uint64_t &) noexcept { ++visits; });
    return size == 0 && values.get(0) == nullptr && visits == 0;
  }
  if (size != 11 || values.get(0) == nullptr || values.get(size) != nullptr ||
      *values.get(0) != 26 || values.get(10) == nullptr ||
      *values.get(10) != 36) {
    return false;
  }
  std::array<const std::uint64_t *, 11> addresses{};
  for (std::size_t i = 0; i < addresses.size(); ++i) {
    addresses[i] = values.get(i);
    if (addresses[i] == nullptr ||
        *addresses[i] !=
            std::uint64_t{26} + static_cast<std::uint64_t>(i)) {
      return false;
    }
  }
  std::size_t visits = 0;
  std::uint64_t sum = 0;
  bool same_addresses = true;
  values.for_each([&](const std::uint64_t &value) noexcept {
    if (visits >= addresses.size() ||
        addresses[visits] != std::addressof(value)) {
      same_addresses = false;
    }
    sum += value;
    ++visits;
  });
  return same_addresses && visits == addresses.size() &&
         values.size() == size && values.get(0) == addresses[0] && sum == 341;
}

inline bool check_rust_linked(
    const rust::LinkedList<rust::VecDeque<std::int32_t>> &rows, bool empty) {
  const std::size_t size = rows.size();
  if (empty) {
    std::size_t visits = 0;
    rows.for_each(
        [&](const rust::VecDeque<std::int32_t> &) noexcept { ++visits; });
    return size == 0 && rows.get(0) == nullptr && visits == 0;
  }
  if (size != 2 || rows.get(0) == nullptr || rows.get(1) == nullptr ||
      rows.get(size) != nullptr) {
    return false;
  }
  std::array<const rust::VecDeque<std::int32_t> *, 2> row_addresses{};
  for (std::size_t i = 0; i < row_addresses.size(); ++i) {
    row_addresses[i] = rows.get(i);
  }
  std::size_t row_visits = 0;
  bool same_row_addresses = true;
  rows.for_each([&](const rust::VecDeque<std::int32_t> &row) noexcept {
    if (row_visits >= row_addresses.size() ||
        row_addresses[row_visits] != std::addressof(row)) {
      same_row_addresses = false;
    }
    ++row_visits;
  });
  if (!same_row_addresses || row_visits != row_addresses.size()) {
    return false;
  }
  const auto *first = row_addresses[0];
  const auto *second = row_addresses[1];
  if (first->size() != 0 || first->get(0) != nullptr) {
    return false;
  }
  std::size_t empty_visits = 0;
  first->for_each([&](const std::int32_t &) noexcept { ++empty_visits; });
  if (empty_visits != 0 || second->size() != 4 ||
      second->get(0) == nullptr || second->get(second->size()) != nullptr) {
    return false;
  }
  std::array<const std::int32_t *, 4> value_addresses{};
  for (std::size_t i = 0; i < value_addresses.size(); ++i) {
    value_addresses[i] = second->get(i);
    if (value_addresses[i] == nullptr ||
        *value_addresses[i] !=
            std::int32_t{7} + static_cast<std::int32_t>(i)) {
      return false;
    }
  }
  std::size_t value_visits = 0;
  std::int32_t sum = 0;
  bool same_value_addresses = true;
  second->for_each([&](const std::int32_t &value) noexcept {
    if (value_visits >= value_addresses.size() ||
        value_addresses[value_visits] != std::addressof(value)) {
      same_value_addresses = false;
    }
    sum += value;
    ++value_visits;
  });
  return same_value_addresses && value_visits == value_addresses.size() &&
         second->size() == 4 && second->get(0) == value_addresses[0] &&
         sum == 34 && rows.size() == size && rows.get(1) == second;
}

} // namespace sequences
