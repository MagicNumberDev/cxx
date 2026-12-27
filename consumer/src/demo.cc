#include "demo/types.hpp"
// cxx-build places the generated headers under the crate name and the path of
// the bridge source, relative to its include directory.
#include "cxx-extension-consumer/src/manual.rs.h"
#include "cxx-extension-consumer/src/templates.rs.h"

#include <mutex>
#include <utility>

namespace demo {

std::size_t handle_id(const NodeHandle &handle) { return handle.get().id(); }

void handle_reset(NodeHandle &handle, std::size_t id) { handle.get().reset(id); }

std::unique_ptr<NodeHandle> make_handle(std::size_t id) {
  return std::unique_ptr<NodeHandle>(new NodeHandle(Node(id)));
}

std::size_t release_handle(std::unique_ptr<NodeHandle> handle) {
  return handle->get().id();
}

std::size_t instance_handle_id(const Handle<Node> &handle) { return handle_id(handle); }

void instance_handle_reset(Handle<Node> &handle, std::size_t id) { handle_reset(handle, id); }

std::unique_ptr<Handle<Node>> make_instance_handle(std::size_t id) { return make_handle(id); }

std::size_t release_instance_handle(std::unique_ptr<Handle<Node>> handle) {
  return release_handle(std::move(handle));
}

std::shared_ptr<Node> NodeCodec::lower(Handle<Node> value) {
  return std::make_shared<Node>(value.get());
}

Handle<Node> make_native_handle(std::size_t id) { return Handle<Node>(Node(id)); }

Handle<Node> NodeArgCodec::lift(std::shared_ptr<Node> value) {
  return Handle<Node>(value ? *value : Node(0));
}

namespace {
std::size_t saved_native = 0;
} // namespace

void save_native_handle(Handle<Node> handle) {
  saved_native = handle.get().id();
}

std::size_t saved_native_id() { return saved_native; }

ClosureFn::Native ClosureFn::lift(ClosureFn::Repr value) {
  auto shared = std::make_shared<rust::Box<Closure>>(std::move(value));
  return [shared](std::int32_t n) -> std::int32_t {
    return call_closure(**shared, n);
  };
}

namespace {
using Callback = std::function<std::int32_t(std::int32_t)>;

class CallbackSlot {
public:
  void replace(Callback next) {
    std::lock_guard<std::mutex> lock(mutex_);
    saved_.swap(next); // The old closure drops after the lock guard.
  }

  std::int32_t invoke(std::int32_t n) {
    Callback current;
    {
      std::lock_guard<std::mutex> lock(mutex_);
      current = saved_;
    }
    // The callback can clear its own slot without invalidating this call.
    return current ? current(n) : -1;
  }

private:
  std::mutex mutex_;
  Callback saved_;
};

CallbackSlot closure_slot;
CallbackSlot transform_slot;
} // namespace

void install_closure(std::function<std::int32_t(std::int32_t)> closure) {
  closure_slot.replace(std::move(closure));
}

std::int32_t invoke_closure(std::int32_t n) { return closure_slot.invoke(n); }

void clear_closure() { closure_slot.replace(nullptr); }

std::unique_ptr<CxxFunction> make_cxx_function(std::int32_t offset) {
  return std::unique_ptr<CxxFunction>(new CxxFunction(
      [offset](std::int32_t n) -> std::int32_t { return n + offset; }));
}

std::int32_t call_cxx_function(const CxxFunction &function, std::int32_t n) {
  return function.get()(n);
}

OptIntCodec::Native OptIntCodec::lift(OptIntCodec::Repr value) {
  if (!value.present) {
    return std::nullopt;
  }
  return value.value;
}

OptIntCodec::Repr OptIntCodec::lower(OptIntCodec::Native value) {
  if (!value) {
    return OptInt{false, 0};
  }
  return OptInt{true, *value};
}

MoveOnlyCodec::Native MoveOnlyCodec::lift(MoveOnlyCodec::Repr value) {
  if (!value) {
    return std::nullopt;
  }
  return std::optional<MoveOnly>(std::move(*value));
}

MoveOnlyCodec::Repr MoveOnlyCodec::lower(MoveOnlyCodec::Native value) {
  if (!value) {
    return nullptr;
  }
  return std::unique_ptr<MoveOnly>(new MoveOnly(std::move(*value)));
}

FailingMoveCodec::Native FailingMoveCodec::lift(FailingMoveCodec::Repr value) {
  if (!value) {
    return std::nullopt;
  }
  throw std::runtime_error("move failed");
}

FailingMoveCodec::Repr FailingMoveCodec::lower(FailingMoveCodec::Native value) {
  if (!value) {
    return nullptr;
  }
  return std::unique_ptr<MoveOnly>(new MoveOnly(std::move(*value)));
}

std::optional<std::int32_t> roundtrip_opt_int(std::optional<std::int32_t> value) {
  return value;
}

std::optional<MoveOnly> roundtrip_opt_move(std::optional<MoveOnly> value) {
  return value;
}

std::optional<MoveOnly> failing_opt_move(std::optional<MoveOnly> value) {
  return value;
}

std::unique_ptr<MoveOnly> make_move_only(std::int32_t value) {
  return std::unique_ptr<MoveOnly>(new MoveOnly(value));
}

void save_transform(Callback transform) { transform_slot.replace(std::move(transform)); }

std::int32_t invoke_saved(std::int32_t n) { return transform_slot.invoke(n); }

void clear() { transform_slot.replace(nullptr); }

} // namespace demo
