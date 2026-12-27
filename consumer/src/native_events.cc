#include "cxx-extension-consumer/src/native_events.rs.h"
#include <future>
#include <stdexcept>
#include <type_traits>
#include <utility>

namespace scoped {
std::int32_t deliver(const Hooks &h, rust::Fn<void(Event &)> first, bool fail) {
  rust::FunctionScope<Hooks> scope(h);
  auto read = scope.bind(on_read);
  auto pair = scope.bind(on_pair);
  // The temporary returned by bind is gone before the first reentry.
  Event event(scope.bind(on_write));
  Context context;
  first(event);
  event.reenter();
  auto copy = read;
  copy(event);
  pair(context, event);
  if (fail) {
    throw std::runtime_error("after delivery");
  }
  return context.snapshot;
}

void invoke_expired(const Hooks &h) {
  // Exercise the guard while the original Rust borrow is still valid.
  std::function<void(Event &)> stale;
  {
    rust::FunctionScope<Hooks> scope(h);
    stale = scope.bind(on_write);
  }
  Event event(stale);
  stale = nullptr; // The event owns its copy, still subject to scope expiry.
  event.reenter();
}

std::int32_t invoke_wrong_thread() {
  // Use only native state so a broken guard cannot send a Rust borrow.
  Context context;
  rust::FunctionScope<Context> scope(context);
  auto read = scope.bind(+[](const Context &c) { return c.snapshot; });
  return std::async(std::launch::async, read).get();
}

Subscription::Subscription(rust::Arc<Listener> listener)
    : fn_(rust::make_owned_function(std::move(listener), on_notify)) {}

std::unique_ptr<Subscription> subscribe(rust::Arc<Listener> listener,
                                        bool fail) {
  std::unique_ptr<Subscription> slot(new Subscription(std::move(listener)));
  if (fail) {
    throw std::runtime_error("subscription failed");
  }
  return slot;
}

std::uint32_t Subscription::notify(std::uint32_t n) const {
  auto active = fn_; // A nested notification may cancel this subscription.
  if (!active) {
    throw std::runtime_error("cancelled");
  }
  return active(*this, n);
}

void Subscription::cancel() const noexcept {
  decltype(fn_) old;
  fn_.swap(old);
}

std::uint32_t Subscription::notify_copy(std::uint32_t n) const {
  // Transfer a separate slot to the worker. Its result or exception returns
  // through the future before the bridge call finishes.
  return std::async(std::launch::async, &Subscription::notify, *this, n).get();
}

std::uint32_t notify_and_release(std::unique_ptr<Subscription> slot,
                                 std::uint32_t n) {
  if (!slot) {
    throw std::invalid_argument("null subscription");
  }
  // Take ownership on the worker so the future cannot defer destruction
  // of the last callback until the caller destroys its shared state.
  auto run = [](std::unique_ptr<Subscription> owned, std::uint32_t value) {
    auto result = owned->notify(value);
    owned.reset();
    return result;
  };
  return std::async(std::launch::async, run, std::move(slot), n).get();
}

static_assert(std::is_nothrow_move_constructible<NativeFunction>::value,
              "move construction must not throw");
static_assert(std::is_nothrow_move_assignable<NativeFunction>::value,
              "move assignment must not throw");
static_assert(!std::is_copy_constructible<NativeFunction>::value &&
                  !std::is_copy_assignable<NativeFunction>::value,
              "use try_clone for an explicit, fallible copy");

namespace {
struct Counter {
  Counter(rust::Arc<Probe> probe, bool fail_copy)
      : probe(std::move(probe)), fail_copy(fail_copy) {}
  Counter(Counter &&) noexcept = default;
  Counter(const Counter &other)
      : probe(other.probe), fail_copy(other.fail_copy), value(other.value) {
    if (fail_copy) {
      throw std::runtime_error("counter copy failed");
    }
  }

  std::uint32_t operator()(std::uint32_t step) {
    if (step == 0) {
      throw std::runtime_error("zero step");
    }
    return value += step;
  }

  rust::Arc<Probe> probe;
  bool fail_copy;
  std::uint32_t value = 0;
};
} // namespace

std::unique_ptr<NativeFunction> native_counter(rust::Arc<Probe> probe,
                                               bool fail_copy) {
  return std::unique_ptr<NativeFunction>(
      new NativeFunction(Counter(std::move(probe), fail_copy)));
}

std::unique_ptr<NativeFunction> empty_function() {
  return std::unique_ptr<NativeFunction>(new NativeFunction(nullptr));
}

std::unique_ptr<NativeFunction>
move_function(std::unique_ptr<NativeFunction> source,
              std::unique_ptr<NativeFunction> destination) {
  if (!source || !destination) {
    throw std::invalid_argument("null function");
  }
  NativeFunction moved(std::move(*source));
  *destination = std::move(moved);
  if (source->has_value() || moved.has_value()) {
    throw std::logic_error("move left a live source");
  }
  return destination;
}
} // namespace scoped
