#pragma once
#include <array>
#include <atomic>
#include <cstddef>
#include <cstdint>
#include <list>
#include <map>
#include <memory>
#include <optional>
#include <utility>
#include <vector>

namespace composition {
struct Item {
  explicit Item(std::int32_t n) : n(n) {}
  Item(const Item &) = delete;
  Item(Item &&) = delete;
  std::int32_t read() const { return n; }
  void reset() { n = 0; }
  std::int32_t n;
};

template <typename T>
struct Entry {
  explicit Entry(std::int32_t n) : item(n) {}
  const T &original(const T &) const { return item; }
  T item;
};

template <typename T>
struct Handle {
  std::shared_ptr<T> ptr;
};

template <typename T>
struct HandleCodec {
  using Native = Handle<T>;
  using Repr = std::shared_ptr<T>;
  static Native lift(Repr ptr) noexcept { return {std::move(ptr)}; }
  static Repr lower(Native handle) noexcept { return std::move(handle.ptr); }
};

using Entries = std::vector<std::optional<Entry<Item>>>;
using Numbers = std::vector<std::optional<std::int32_t>>;
using Pointers = std::vector<std::shared_ptr<std::int32_t>>;
using PairArrays =
    std::list<std::pair<std::int32_t, std::array<std::uint16_t, 3>>>;

inline std::unique_ptr<PairArrays> make_pairs() {
  auto pairs = std::make_unique<PairArrays>();
  pairs->emplace_back(71, std::array<std::uint16_t, 3>{5, 8, 13});
  pairs->emplace_back(-19, std::array<std::uint16_t, 3>{21, 34, 55});
  return pairs;
}

inline std::atomic<std::size_t> destroyed_pairs{0};
inline std::size_t pair_drops() noexcept {
  return destroyed_pairs.load(std::memory_order_relaxed);
}

// Transfer the allocation intact. Count only completed native destruction,
// independent of temporary smart pointer objects created by the bridge.
inline std::shared_ptr<PairArrays> share_pairs(std::unique_ptr<PairArrays> p) {
  if (!p) {
    return {};
  }
  return std::shared_ptr<PairArrays>(p.release(), [](PairArrays *pairs) noexcept {
    delete pairs;
    destroyed_pairs.fetch_add(1, std::memory_order_relaxed);
  });
}

inline std::size_t pair_owners(const std::shared_ptr<PairArrays> &p) noexcept {
  return static_cast<std::size_t>(p.use_count());
}

struct Store {
  std::map<std::int32_t, std::int32_t> weights{{7, 91}};
  Entries rows{2};
  Numbers numbers{std::nullopt, 42};
  Pointers pointers{nullptr, std::make_shared<std::int32_t>(31)};
  PairArrays pair_arrays;
  Store() {
    rows[1].emplace(17);
    pair_arrays.emplace_back(29, std::array<std::uint16_t, 3>{4, 19, 60000});
    pair_arrays.emplace_back(-37, std::array<std::uint16_t, 3>{0, 65535, 513});
  }
};
inline std::unique_ptr<Store> store() { return std::make_unique<Store>(); }

// Both projections keep the original Store alive through its control block.
inline Handle<Entry<Item>> share_row(std::unique_ptr<Store> s) {
  if (!s) {
    return {};
  }
  std::shared_ptr<Store> owner(std::move(s));
  auto &row = owner->rows.at(1).value();
  return {std::shared_ptr<Entry<Item>>(owner, std::addressof(row))};
}

inline Handle<Item> share_item(Handle<Entry<Item>> row) noexcept {
  if (!row.ptr) {
    return {};
  }
  return {std::shared_ptr<Item>(row.ptr, std::addressof(row.ptr->item))};
}

inline const Entry<Item> &row_ref(const Store &s) { return *s.rows[1]; }
inline Item &writable(Store &s) { return s.rows[1]->item; }
inline const std::map<std::int32_t, std::int32_t> &weights(const Store &s) {
  return s.weights;
}
inline const Entries &entries(const Store &s) { return s.rows; }
inline const Numbers &numbers(const Store &s) { return s.numbers; }
inline const Pointers &pointers(const Store &s) { return s.pointers; }
inline const PairArrays &pair_array_list(const Store &s) {
  return s.pair_arrays;
}
inline const Entries &again(const Store &s) { return s.rows; }
inline const Numbers &more(const Store &s) { return s.numbers; }
inline const Item &item_of(const Entry<Item> &entry) { return entry.item; }
inline std::int32_t value(const Entry<Item> &entry) { return entry.item.n; }
} // namespace composition
