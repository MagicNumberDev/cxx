// The C++ side of the demo: a class template, and free functions that hand out
// and take back instances of it.
#pragma once
#include <cstdint>
#include <functional>
#include <memory>
#include <optional>
#include <utility>

#include "rust/cxx.h"

namespace demo {

class Node {
public:
  explicit Node(std::size_t id) : id_(id) {}
  std::size_t id() const { return id_; }
  void reset(std::size_t id) { id_ = id; }

private:
  std::size_t id_;
};

template <typename T>
class Handle {
public:
  explicit Handle(T value) : value_(std::move(value)) {}
  const T &get() const { return value_; }
  T &get() { return value_; }

private:
  T value_;
};

// The handwritten stand-in for a named instance of `Handle<Node>`.
using NodeHandle = Handle<Node>;

// The native API creates and consumes handles by value. Since an instance of
// a class template cannot be declared in the handwritten bridge as anything
// but an opaque type, ownership crosses the bridge behind a unique_ptr, and
// the by-value signatures are wrapped accordingly.
std::size_t handle_id(const NodeHandle &handle);
void handle_reset(NodeHandle &handle, std::size_t id);
std::unique_ptr<NodeHandle> make_handle(std::size_t id);
std::size_t release_handle(std::unique_ptr<NodeHandle> handle);

// The same functions for the bridge that names the instance in
// `#[cxx_instance(...)]`. A bridge defines an entry point for every function
// it declares, named after the function's Rust name, so two bridges in one
// crate cannot declare a function under the same name. These spell the type as
// the template does, and forward to the ones above.
std::size_t instance_handle_id(const Handle<Node> &handle);
void instance_handle_reset(Handle<Node> &handle, std::size_t id);
std::unique_ptr<Handle<Node>> make_instance_handle(std::size_t id);
std::size_t release_instance_handle(std::unique_ptr<Handle<Node>> handle);

// A native function returns a handle by value. The bridge names the owning
// pointer type that Rust receives, and the codec lowers one into the other.
struct NodeCodec {
  using Native = Handle<Node>;
  using Repr = std::shared_ptr<Node>;
  static Repr lower(Native value);
};

Handle<Node> make_native_handle(std::size_t id);

// The reverse direction: the bridge declares `SharedPtr<Node>` and the codec
// lifts it into the native `Handle<Node>` that the C++ function takes.
struct NodeArgCodec {
  using Native = Handle<Node>;
  using Repr = std::shared_ptr<Node>;
  static Native lift(Repr value);
};

void save_native_handle(Handle<Node> handle);
std::size_t saved_native_id();

// An owning callback through the extension path: `Closure` is the Rust
// opaque context; `ClosureFn` lifts its box into a std::function whose copies
// share the context.
struct Closure;

struct ClosureFn {
  using Native = std::function<std::int32_t(std::int32_t)>;
  using Repr = rust::Box<Closure>;
  static Native lift(Repr value);
};

void install_closure(std::function<std::int32_t(std::int32_t)> closure);
std::int32_t invoke_closure(std::int32_t n);
void clear_closure();

// A C++-created owning function called explicitly from Rust.
class CxxFunction {
public:
  explicit CxxFunction(std::function<std::int32_t(std::int32_t)> fn)
      : fn_(std::move(fn)) {}

  const std::function<std::int32_t(std::int32_t)> &get() const { return fn_; }

private:
  std::function<std::int32_t(std::int32_t)> fn_;
};

std::unique_ptr<CxxFunction> make_cxx_function(std::int32_t offset);
std::int32_t call_cxx_function(const CxxFunction &function, std::int32_t n);

// std::optional through the C1/C2 codecs. A scalar value travels in a shared
// struct with an explicit presence flag; a move-only value travels in a
// UniquePtr where null means absence.
struct OptInt;

struct OptIntCodec {
  using Native = std::optional<std::int32_t>;
  using Repr = OptInt;
  static Native lift(Repr value);
  static Repr lower(Native value);
};

class MoveOnly {
public:
  explicit MoveOnly(std::int32_t value) : value_(value) {}
  MoveOnly(const MoveOnly &) = delete;
  MoveOnly &operator=(const MoveOnly &) = delete;
  MoveOnly(MoveOnly &&other) noexcept : value_(other.value_) {
    other.value_ = -1;
  }
  MoveOnly &operator=(MoveOnly &&other) noexcept {
    value_ = other.value_;
    other.value_ = -1;
    return *this;
  }
  std::int32_t value() const { return value_; }

private:
  std::int32_t value_;
};

struct MoveOnlyCodec {
  using Native = std::optional<MoveOnly>;
  using Repr = std::unique_ptr<MoveOnly>;
  static Native lift(Repr value);
  static Repr lower(Native value);
};

struct FailingMoveCodec {
  using Native = std::optional<MoveOnly>;
  using Repr = std::unique_ptr<MoveOnly>;
  static Native lift(Repr value);
  static Repr lower(Native value);
};

std::optional<std::int32_t> roundtrip_opt_int(std::optional<std::int32_t> value);
std::optional<MoveOnly> roundtrip_opt_move(std::optional<MoveOnly> value);
std::optional<MoveOnly> failing_opt_move(std::optional<MoveOnly> value);
std::unique_ptr<MoveOnly> make_move_only(std::int32_t value);

// The manual and codec paths use separate slots, with identical lifetimes.
void save_transform(std::function<std::int32_t(std::int32_t)> transform);

// The handwritten stand-in for an owning callback.
//
// Headers listed in `include!` are included before the bridge declares its
// types, so `Transform` cannot be named here: the function template deduces
// it from the generated code that calls `install`. For the same reason the
// definition belongs in this header, where it is instantiated in each bridge
// that calls `install`. `call` is the Rust side of the callback, declared by
// that bridge; it is found at that point because the lookup of a call with an
// argument of the bridge's type extends to the namespace of that type.
//
// Rust's closure lives inside the box. Every copy of the std::function shares
// ownership of the box through the shared_ptr captured by value, so the last
// copy to go away is the one that releases the closure.
template <typename Transform>
void install(rust::Box<Transform> transform) {
  auto shared =
      std::shared_ptr<rust::Box<Transform>>(new rust::Box<Transform>(std::move(transform)));
  save_transform([shared](std::int32_t n) { return call(**shared, n); });
}
std::int32_t invoke_saved(std::int32_t n);
void clear();

} // namespace demo
