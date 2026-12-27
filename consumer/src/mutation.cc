#include "demo/mutation.hpp"
#include "cxx-extension-consumer/src/mutation.rs.h"
#include <stdexcept>
#include <utility>

namespace mutation {
namespace {
std::size_t live_resources = 0;
std::size_t destroyed = 0;
std::size_t moved = 0;
} // namespace

Resource::Resource(std::int32_t id) : id(id) { ++live_resources; }
Resource::~Resource() {
  --live_resources;
  ++destroyed;
}
Ticket::Ticket(std::int32_t id) : resource(std::make_unique<Resource>(id)) {
  if (id < 0) {
    throw std::runtime_error("ticket construction failed");
  }
}
Ticket::Ticket(Ticket &&other) noexcept : resource(std::move(other.resource)) {
  ++moved;
}
std::unique_ptr<Slots> make_slots(bool fail) {
  auto slots = std::make_unique<Slots>(3);
  slots->at(0).emplace(1);
  slots->at(2).emplace(fail ? -1 : 3);
  return slots;
}
void replace(Slots &slots, const Session &session, std::int32_t id) {
  if (try_edit(session)) {
    throw std::logic_error("reentrant edit accepted");
  }
  Ticket candidate(id);
  slots.at(0).emplace(std::move(candidate));
}
void update_first(Slots &slots, std::int32_t id) {
  slots.at(0).value().update(id);
}
void clear_first(Slots &slots) { slots.at(0).reset(); }
std::size_t live() { return live_resources; }
std::size_t moves() { return moved; }
std::size_t drops() { return destroyed; }

namespace {
thread_local std::size_t destroyed_derived = 0;
} // namespace

// Two polymorphic bases exercise adjustment to a secondary base subobject.
struct Prefix {
  virtual ~Prefix() = default;
};
struct Derived final : Prefix, Base {
  ~Derived() override { ++destroyed_derived; }
};

std::unique_ptr<Base> make_base(bool derived) {
  if (derived) {
    return std::make_unique<Derived>();
  }
  return std::make_unique<Base>();
}
const Base &as_base(const Derived &value) noexcept {
  return static_cast<const Base &>(value);
}
const Derived &as_derived(const Base &value) {
  return dynamic_cast<const Derived &>(value);
}
bool base_is_adjusted(const Derived &value) noexcept {
  return static_cast<const void *>(std::addressof(value)) !=
         static_cast<const void *>(std::addressof(as_base(value)));
}
std::size_t derived_drops() noexcept { return destroyed_derived; }
} // namespace mutation
