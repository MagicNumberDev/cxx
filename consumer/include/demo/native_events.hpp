#pragma once
#include "rust/cxx_function.h"
#include <cstdint>
#include <functional>
#include <memory>
#include <utility>

namespace scoped {
struct Hooks;
class Event {
public:
  explicit Event(std::function<void(Event &)> next) noexcept
      : next_(std::move(next)) {}
  Event(const Event &) = delete;
  Event(Event &&) = delete;
  Event *operator&() = delete;
  const Event *operator&() const = delete;
  void reenter() { next_(*this); }
  void bump() { ++value_; }
  std::int32_t count() const { return value_; }

private:
  std::function<void(Event &)> next_;
  std::int32_t value_ = 0;
};
struct Context {
  std::int32_t snapshot = 0;
  void record(const Event &e) { snapshot = e.count(); }
};

// Synchronous, on the caller's thread. Neither the callbacks nor any of the
// stack objects passed to them may be retained after delivery.
std::int32_t deliver(const Hooks &, rust::Fn<void(Event &)>, bool);
void invoke_expired(const Hooks &);
std::int32_t invoke_wrong_thread();

struct Listener;
class Subscription {
public:
  explicit Subscription(rust::Arc<Listener>);
  std::uint32_t notify(std::uint32_t n) const;
  std::uint32_t notify_copy(std::uint32_t n) const;
  void cancel() const noexcept;

private:
  // Use each slot on one thread at a time. Copies share only the Rust Arc.
  mutable std::function<std::uint32_t(const Subscription &, std::uint32_t)> fn_;
};
std::unique_ptr<Subscription> subscribe(rust::Arc<Listener>, bool fail);

std::uint32_t notify_and_release(std::unique_ptr<Subscription>, std::uint32_t);

struct Probe;
using NativeFunction = rust::CxxFunction<std::uint32_t(std::uint32_t)>;
std::unique_ptr<NativeFunction> native_counter(rust::Arc<Probe>,
                                               bool fail_copy);
std::unique_ptr<NativeFunction> empty_function();
std::unique_ptr<NativeFunction>
move_function(std::unique_ptr<NativeFunction> source,
              std::unique_ptr<NativeFunction> destination);
} // namespace scoped
