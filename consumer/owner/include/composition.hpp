#pragma once
#include <cstdint>
#include <memory>
#include <optional>
#include <vector>

namespace composition {
struct Item {
  explicit Item(std::int32_t n) : n(n) {}
  Item(const Item &) = delete;
  Item(Item &&) = delete;
  std::int32_t n;
};

template <typename T>
struct Entry {
  explicit Entry(std::int32_t n) : item(n) {}
  T item;
};

using Entries = std::vector<std::optional<Entry<Item>>>;
using Numbers = std::vector<std::optional<std::int32_t>>;
using Pointers = std::vector<std::shared_ptr<std::int32_t>>;
struct Store {
  Entries rows{2};
  Numbers numbers{std::nullopt, 42};
  Pointers pointers{nullptr, std::make_shared<std::int32_t>(31)};
  Store() { rows[1].emplace(17); }
};
inline std::unique_ptr<Store> store() { return std::make_unique<Store>(); }
inline const Entries &entries(const Store &s) { return s.rows; }
inline const Numbers &numbers(const Store &s) { return s.numbers; }
inline const Pointers &pointers(const Store &s) { return s.pointers; }
inline const Entries &again(const Store &s) { return s.rows; }
inline const Numbers &more(const Store &s) { return s.numbers; }
inline const Item &item_of(const Entry<Item> &entry) { return entry.item; }
inline std::int32_t value(const Entry<Item> &entry) { return entry.item.n; }
} // namespace composition
