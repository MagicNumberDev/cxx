#pragma once
#include <cstdint>
#include <memory>
#include <stdexcept>

namespace access_test {
class Inventory {
public:
  Inventory() = default;
  Inventory(const Inventory &) = delete;
  Inventory(Inventory &&) = delete;
  virtual ~Inventory() = default;
  Inventory *operator&() = delete;
  const Inventory *operator&() const = delete;
  virtual std::int32_t size() const = 0;
  virtual void clear() = 0;
  virtual std::int32_t mode() const = 0;
  virtual std::int32_t mode() = 0;
};

struct Prefix {
  virtual ~Prefix() = default;
  std::int32_t sentinel = 123;
};
struct Storage final : Prefix, Inventory {
  std::int32_t count = 17;
  std::int32_t size() const override { return count; }
  void clear() override { count = 0; }
  std::int32_t mode() const override { return sentinel; }
  std::int32_t mode() override { return -sentinel; }
};
class Player {
public:
  virtual ~Player() = default;
  virtual Inventory &getInventory() const = 0;
};
struct User final : Player {
  mutable Storage items;
  Inventory &getInventory() const override { return items; }
};
inline std::unique_ptr<Player> player() { return std::unique_ptr<Player>(new User); }
inline bool adjusted(const Inventory &v) {
  const auto *derived = dynamic_cast<const Storage *>(std::addressof(v));
  return derived && static_cast<const void *>(derived) !=
                        static_cast<const void *>(std::addressof(v)) &&
         static_cast<const Inventory *>(derived) == std::addressof(v);
}
inline std::shared_ptr<Inventory> shared_inventory() {
  auto user = std::make_shared<User>();
  return std::shared_ptr<Inventory>(user, std::addressof(user->getInventory()));
}
inline std::size_t owners(const std::shared_ptr<Inventory> &p) {
  return static_cast<std::size_t>(p.use_count());
}
inline std::unique_ptr<Inventory> unique_inventory() {
  return std::unique_ptr<Inventory>(new Storage);
}
inline bool same(Inventory &a, Inventory &b) {
  return std::addressof(a) == std::addressof(b);
}
inline std::int32_t inspect(const Inventory &v) { return v.size(); }
inline std::int32_t inspect(Inventory &) { return -1; }
inline const Inventory &read(const Inventory &v) { return v; }
inline std::int32_t &live() {
  static thread_local std::int32_t counter = 0;
  return counter;
}
inline std::int32_t active() { return live(); }
inline Inventory &checked(Inventory &v, bool fail) {
  struct Guard {
    Guard() { ++live(); }
    ~Guard() { --live(); }
  } guard;
  if (fail) {
    throw std::invalid_argument("rejected");
  }
  return v;
}
Inventory &rust_identity(Inventory &) noexcept;
inline Inventory &roundtrip(Inventory &v) { return rust_identity(v); }
} // namespace access_test
