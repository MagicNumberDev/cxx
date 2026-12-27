#include "demo/open_codec.hpp"
#include "cxx-extension-consumer/src/open_codec.rs.h"
#include <new>

namespace open_codec {
namespace {
thread_local Stats counts{};
thread_local bool fail_allocation = false;
} // namespace

Stats take_stats() noexcept { return std::exchange(counts, Stats{}); }
void fail_next_allocation() noexcept { fail_allocation = true; }

namespace model {
Parcel::Parcel(std::int32_t id) noexcept : id(id) { ++counts.created; }
Parcel::Parcel(Parcel &&other) noexcept
    : id(other.id), owns(std::exchange(other.owns, false)) {
  ++counts.moves;
}
Parcel::~Parcel() noexcept {
  ++counts.destroyed;
  if (owns) {
    ++counts.released;
  }
}
void *Parcel::operator new(std::size_t size) noexcept {
  ++counts.attempts;
  if (std::exchange(fail_allocation, false)) {
    return nullptr;
  }
  return ::operator new(size, std::nothrow);
}
void Parcel::operator delete(void *ptr) noexcept {
  ++counts.frees;
  ::operator delete(ptr);
}
} // namespace model

Slot pass_item(Slot item, bool fail) {
  ++counts.calls;
  if (fail) {
    throw std::runtime_error("parcel target");
  }
  return item;
}

std::vector<Parcel> batch(std::vector<Parcel> items,
                          std::unique_ptr<Parcel> tail) {
  ++counts.calls;
  if (tail) {
    items.push_back(std::move(*tail));
  }
  return items;
}
} // namespace open_codec
