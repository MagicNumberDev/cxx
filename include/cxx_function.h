#pragma once

#include "rust/cxx.h"
#include <functional>
#include <memory>
#include <stdexcept>
#include <thread>
#include <utility>

namespace rust {
inline namespace cxxbridge1 {

// For a synchronous API that never retains its callbacks or their arguments:
//   rust::FunctionScope<Hooks> scope(hooks);
//   visit(scope.bind(on_event));  // on_event(const Hooks &, Event &)
// Keep the borrowed context alive through the scope and every nested call.
// Create, use and destroy the scope on the calling thread. Copies may be
// invoked reentrantly on that thread only. A wrong-thread or expired call
// throws std::logic_error before accessing Rust. Use a reentrant Fn target.
template <typename T>
class FunctionScope final {
  struct State {
    explicit State(const T &value)
        : owner(std::this_thread::get_id()), context(std::addressof(value)) {}
    const std::thread::id owner;
    const T *context;
  };

public:
  explicit FunctionScope(const T &context)
      : state_(std::make_shared<State>(context)) {}
  FunctionScope(const T &&) = delete;
  FunctionScope(const FunctionScope &) = delete;
  FunctionScope &operator=(const FunctionScope &) = delete;
  ~FunctionScope() noexcept { state_->context = nullptr; }

  template <typename R, typename... Args>
  std::function<R(Args...)> bind(R (*invoke)(const T &, Args...)) & {
    if (!invoke) {
      throw std::invalid_argument("null callback");
    }
    auto state = state_;
    return [state, invoke](Args... args) -> R {
      // Only the owner ever reads or clears the borrowed pointer.
      if (state->owner != std::this_thread::get_id()) {
        throw std::logic_error("callback on wrong thread");
      }
      if (!state->context) {
        throw std::logic_error("expired callback");
      }
      return invoke(*state->context, std::forward<Args>(args)...);
    };
  }

private:
  std::shared_ptr<State> state_;
};

// For a retaining API: install(rust::make_owned_function(std::move(ctx), run)).
// The bridge requires T: Send + Sync + 'static for Arc<T>. Copies share T,
// and each invocation passes its own strong reference to Rust. The final
// release may run on any thread. Argument borrows still end with the call.
// Synchronize access to mutable slots and take a snapshot before invoking or
// replacing a callback. Release old targets outside locks to allow reentry.
template <typename T, typename R, typename... Args>
std::function<R(Args...)> make_owned_function(Arc<T> context,
                                              R (*invoke)(Arc<T>, Args...)) {
  if (!context.get() || !invoke) {
    throw std::invalid_argument("empty owned callback");
  }
  return [context, invoke](Args... args) -> R {
    return invoke(context, std::forward<Args>(args)...);
  };
}

// Expose a concrete alias of CxxFunction<R(Args...)> as an opaque C++ type
// behind UniquePtr. Bind call and try_clone as Result-returning methods:
// empty targets, invocation and copy failures propagate to the bridge.
// As with the other adapters, use Result for fallible factories too. The
// default bridge catches std::exception. Translate other exceptions first.
// The caller keeps the object alive during a call. No thread safety or
// reentrancy is implied for native targets. Rust panics must never unwind
// through C++. Use a fallible Rust trampoline for recoverable errors.
template <typename Signature>
class CxxFunction;

template <typename R, typename... Args>
class CxxFunction<R(Args...)> final {
public:
  explicit CxxFunction(std::function<R(Args...)> fn) noexcept
      : fn_(std::move(fn)) {}

  // Copy a handle only through try_clone. Moving between distinct handles
  // leaves the source empty. Self-move assignment preserves the target.
  CxxFunction(const CxxFunction &) = delete;
  CxxFunction &operator=(const CxxFunction &) = delete;
  CxxFunction(CxxFunction &&other) noexcept { fn_.swap(other.fn_); }
  CxxFunction &operator=(CxxFunction &&other) noexcept {
    if (this != &other) {
      CxxFunction incoming(std::move(other));
      fn_.swap(incoming.fn_); // Release the old target after replacement.
    }
    return *this;
  }

  bool has_value() const noexcept { return static_cast<bool>(fn_); }

  R call(Args... args) const {
    require_target();
    return fn_(std::forward<Args>(args)...);
  }

  // Copy the std::function target. Value captures are copied and shared
  // owners stay shared. A throwing copy leaves the original handle intact.
  std::unique_ptr<CxxFunction> try_clone() const {
    require_target();
    return std::unique_ptr<CxxFunction>(new CxxFunction(fn_));
  }

private:
  void require_target() const {
    if (!fn_) {
      throw std::runtime_error("empty function");
    }
  }

  std::function<R(Args...)> fn_;
};

} // namespace cxxbridge1
} // namespace rust
