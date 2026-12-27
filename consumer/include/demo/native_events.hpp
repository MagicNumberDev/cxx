#pragma once
#include "rust/cxx.h"
#include <cstdint>
#include <functional>

namespace scoped {
struct Hooks;
class Event {
public:
  explicit Event(const std::function<void(Event &)> &next) : next_(next) {}
  Event(const Event &) = delete;
  Event(Event &&) = delete;
  Event *operator&() = delete;
  const Event *operator&() const = delete;
  void reenter() { next_(*this); }
  void bump() { ++value_; }
  std::int32_t count() const { return value_; }

private:
  const std::function<void(Event &)> &next_;
  std::int32_t value_ = 0;
};
struct Context {
  std::int32_t snapshot = 0;
  void record(const Event &e) { snapshot = e.count(); }
};
std::int32_t deliver(rust::Box<Hooks>, rust::Fn<void(Event &)>, bool);
} // namespace scoped
