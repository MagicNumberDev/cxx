#pragma once
#include <composition.hpp>
#include "rust/cxx.h"
#include <cstdint>
#include <array>
#include <set>
#include <unordered_set>
#include <tuple>
#include <variant>
#include <map>
#include <memory>
#include <optional>
#include <stdexcept>
#include <string>
#include <unordered_map>
#include <vector>

namespace composition {
inline bool operator<(const Item &a, const Item &b) {
  if (a.n < 0 || b.n < 0) throw std::invalid_argument("key rejected");
  return a.n < b.n;
}
} // namespace composition

namespace collections {
inline bool check_rust_maps(const rust::BTreeMap<std::int32_t, rust::String> &a,
                            const rust::HashMap<std::int32_t, std::int32_t> &b) {
  std::int32_t order = 0;
  a.for_each([&](std::int32_t k, const rust::String &) noexcept {
    order = 10 * order + k;
  });
  std::int32_t sum = 0;
  b.for_each([&](std::int32_t, std::int32_t v) noexcept { sum += v; });
  return a.size() == 2 && a.get(7) && a.get(7)->size() == 3 && !a.get(3) &&
         order == 27 && b.size() == 2 && b.get(4) && *b.get(4) == 13 &&
         !b.get(0) && sum == 103;
}
struct Value {
  explicit Value(std::int32_t v) : n(v) {}
  Value(const Value &) = delete;
  Value(Value &&) = delete;
  const Value *operator&() const = delete;
  std::int32_t number() const { return n; }
  std::int32_t n;
};
inline bool check_sets(const rust::BTreeSet<std::int32_t> &a,
                       const rust::HashSet<std::int32_t> &b,
                       const rust::Tuple<std::int32_t, rust::String,
                                         rust::BTreeSet<std::int32_t>> &t) {
  std::int32_t order = 0;
  a.for_each([&](std::int32_t k) noexcept { order = order * 10 + k; });
  return a.size() == 2 && order == 39 && b.get(4) && !b.get(5) &&
         t.get<0>() == 9 && t.get<1>().size() == 3 && t.get<2>().get(3);
}
struct Explode {
  Explode() = default;
  Explode(const Explode &) = delete;
  Explode(Explode &&) { throw std::invalid_argument("move"); }
  Explode &operator=(Explode &&) = default;
};
using Choice = std::variant<std::int32_t, std::int32_t, Explode>;
using Record = std::tuple<std::int32_t, std::pair<std::int32_t, std::string>,
                          std::array<std::optional<Value>, 2>>;
using Ordered = std::map<composition::Item, std::optional<Value>>;
using Hashed = std::unordered_map<std::int32_t, std::string>;
struct Tables {
  std::set<std::int32_t> sorted{4, 1};
  std::unordered_set<std::int32_t> unique{3, 6};
  Record record;
  std::array<std::int32_t, 0> empty{};
  Choice choice{std::in_place_index<1>, 13};
  Choice failed;
  Ordered ordered;
  std::vector<Hashed> hashed{1};
  composition::Item invalid{-1};
  Tables() {
    std::get<0>(record) = 8;
    std::get<1>(record) = {7, "abc"};
    std::get<2>(record)[1].emplace(81);
    try {
      failed = Choice(std::in_place_index<2>);
    } catch (const std::invalid_argument &) {
      if (!failed.valueless_by_exception()) throw;
    }
    ordered.emplace(std::piecewise_construct, std::forward_as_tuple(9),
                    std::forward_as_tuple(std::in_place, 40));
    ordered.emplace(std::piecewise_construct, std::forward_as_tuple(2),
                    std::forward_as_tuple(std::nullopt));
    hashed.front().emplace(5, "five");
  }
};
inline std::unique_ptr<Tables> tables() { return std::make_unique<Tables>(); }
inline const std::set<std::int32_t> &sorted(const Tables &s) { return s.sorted; }
inline const std::unordered_set<std::int32_t> &unique(const Tables &s) { return s.unique; }
inline const Record &record(const Tables &s) { return s.record; }
inline const std::array<std::int32_t, 0> &empty(const Tables &s) { return s.empty; }
inline const Choice &choice(const Tables &s, bool fail) {
  return fail ? s.failed : s.choice;
}
inline const Ordered &ordered(const Tables &v) { return v.ordered; }
inline const composition::Item &bad_key(const Tables &v) { return v.invalid; }
inline const std::vector<Hashed> &hashed(const Tables &v) { return v.hashed; }
inline const Hashed &identity(const Hashed &v) { return v; }
inline std::unique_ptr<Hashed> owned() { return std::make_unique<Hashed>(); }
} // namespace collections
