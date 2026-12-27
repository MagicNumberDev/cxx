#pragma once
#include "rust/cxx.h"
#include <functional>
#include <memory>
#include <mutex>
#include <string_view>

namespace demo {
struct Listener;
class Event;
using Handler = std::function<void(const Event &)>;
struct Subscription {
  std::mutex lock;
  Handler handler;
};

class Event {
public:
  Event(Subscription &slot, std::string_view a, std::string_view b)
      : slot_(slot), a_(a), b_(b) {}
  rust::Slice<const std::uint8_t> first() const { return bytes(a_); }
  rust::Slice<const std::uint8_t> second() const { return bytes(b_); }
  void unsubscribe() const {
    Handler old;
    std::lock_guard<std::mutex> guard(slot_.lock);
    old.swap(slot_.handler); // The guard is destroyed before old.
  }
  bool nested() const {
    Handler active;
    {
      std::lock_guard<std::mutex> guard(slot_.lock);
      active = slot_.handler;
    }
    if (active) active(*this);
    return static_cast<bool>(active);
  }

private:
  static rust::Slice<const std::uint8_t> bytes(std::string_view s) {
    return {reinterpret_cast<const std::uint8_t *>(s.data()), s.size()};
  }
  Subscription &slot_;
  std::string_view a_, b_;
};
void deliver(rust::Box<Listener>, rust::Slice<const std::uint8_t>,
             rust::Slice<const std::uint8_t>);
} // namespace demo
