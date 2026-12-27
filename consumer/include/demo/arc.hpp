#pragma once

#include "rust/cxx.h"

#include <cstddef>
#include <cstdint>
#include <stdexcept>
#include <type_traits>
#include <utility>

namespace arc_demo {
struct Item;

static_assert(!std::is_default_constructible_v<rust::Arc<Item>>);
static_assert(!std::is_default_constructible_v<rust::Weak<Item>>);
static_assert(std::is_copy_constructible_v<rust::Arc<Item>>);
static_assert(std::is_move_constructible_v<rust::Arc<Item>>);
static_assert(std::is_copy_constructible_v<rust::Weak<Item>>);
static_assert(std::is_move_constructible_v<rust::Weak<Item>>);
static_assert(
    std::is_same_v<decltype(std::declval<const rust::Arc<Item> &>().get()),
                   const Item *>);
static_assert(std::is_same_v<decltype(std::declval<rust::Arc<Item> &>().get()),
                             const Item *>);
static_assert(noexcept(std::declval<const rust::Arc<Item> &>().get()));
static_assert(
    std::is_same_v<decltype(std::declval<rust::Arc<Item> &>().downgrade()),
                   rust::Weak<Item>>);
static_assert(
    std::is_same_v<decltype(std::declval<rust::Weak<Item> &>().upgrade()),
                   rust::Option<rust::Arc<Item>>>);
static_assert(std::is_same_v<
              decltype(std::declval<const rust::Option<rust::Arc<Item>> &>()
                           .as_ref()),
              const rust::Arc<Item> *>);

bool check_empty_weak(rust::Weak<Item> weak) noexcept;
bool check_shared(rust::Arc<Item> arc, rust::Weak<Item> weak,
                  std::int32_t value, std::size_t strong,
                  std::size_t weak_count) noexcept;

inline bool cpp_observe(rust::Arc<Item> arc, rust::Weak<Item> weak,
                        std::int32_t value) noexcept {
  rust::Arc<Item> copy = arc;
  rust::Arc<Item> owner(std::move(copy));
  // A moved-from Arc must stay on the C++ side of the bridge.
  if (copy.get() != nullptr || owner.get() != arc.get()) {
    return false;
  }

  rust::Weak<Item> downgraded = owner.downgrade();
  rust::Weak<Item> moved(std::move(downgraded));
  if (!check_empty_weak(std::move(downgraded))) {
    return false;
  }

  // Replacing a live weak reference must release its previous count.
  rust::Weak<Item> watcher = weak;
  watcher = std::move(moved);
  if (!check_empty_weak(std::move(moved))) {
    return false;
  }
  {
    rust::Option<rust::Arc<Item>> upgraded = watcher.upgrade();
    const rust::Arc<Item> *held = upgraded.as_ref();
    if (held == nullptr || held->get() != arc.get()) {
      return false;
    }
  }
  return check_shared(std::move(owner), std::move(watcher), value, 3, 3);
}

inline rust::Arc<Item> cpp_roundtrip_arc(rust::Arc<Item> value) noexcept {
  rust::Arc<Item> copied = value;
  rust::Arc<Item> moved(std::move(copied));
  return moved;
}

inline rust::Weak<Item> cpp_roundtrip_weak(rust::Weak<Item> value) noexcept {
  rust::Weak<Item> copied = value;
  rust::Weak<Item> moved(std::move(copied));
  return moved;
}

inline rust::Weak<Item> cpp_moved_weak(rust::Weak<Item> value) noexcept {
  rust::Weak<Item> owner(std::move(value));
  return value;
}

inline rust::Weak<Item> cpp_downgrade(rust::Arc<Item> value) noexcept {
  return value.downgrade();
}

inline rust::Option<rust::Arc<Item>>
cpp_upgrade(rust::Weak<Item> value) noexcept {
  return value.upgrade();
}

inline void cpp_drop_arc(rust::Arc<Item>) noexcept {}

inline rust::Arc<Item> cpp_throw_arc(rust::Arc<Item> value,
                                     rust::Weak<Item> weak, bool fail) {
  rust::Arc<Item> copy = value;
  rust::Weak<Item> watcher = weak;
  rust::Option<rust::Arc<Item>> upgraded = watcher.upgrade();
  const rust::Arc<Item> *held = upgraded.as_ref();
  if (held == nullptr || held->get() != value.get()) {
    throw std::logic_error("arc state lost");
  }
  if (fail) {
    throw std::runtime_error("arc rejected");
  }
  return *held;
}

inline rust::Option<rust::Arc<Item>>
cpp_roundtrip_option(rust::Option<rust::Arc<Item>> value) noexcept {
  const rust::Arc<Item> *held = value.as_ref();
  if (held == nullptr) {
    return {};
  }
  return rust::Option<rust::Arc<Item>>(*held);
}

inline rust::Option<rust::Option<rust::Arc<Item>>> cpp_roundtrip_nested(
    rust::Option<rust::Option<rust::Arc<Item>>> value) noexcept {
  return value;
}
} // namespace arc_demo
