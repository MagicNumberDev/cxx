#include "cxx-extension-consumer/src/native_events.rs.h"
#include <stdexcept>

namespace scoped {
std::int32_t deliver(rust::Box<Hooks> h, rust::Fn<void(Event &)> first,
                     bool fail) {
  // The owning box outlives all local functions and both stack objects.
  // All callbacks run on this thread. Nothing is retained after delivery.
  std::function<void(Event &)> write = [&](Event &e) { on_write(*h, e); };
  std::function<void(const Event &)> read = [&](const Event &e) {
    on_read(*h, e);
  };
  std::function<void(Context &, Event &)> pair = [&](Context &c, Event &e) {
    on_pair(*h, c, e);
  };
  Event event(write);
  Context context;
  first(event);
  auto copy = write;
  copy(event);
  read(event);
  pair(context, event);
  if (fail) {
    throw std::runtime_error("after delivery");
  }
  return context.snapshot;
}
} // namespace scoped
