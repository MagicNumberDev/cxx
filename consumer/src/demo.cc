#include "demo/types.hpp"
// cxx-build places the generated headers under the crate name and the path of
// the bridge source, relative to its include directory.
#include "cxx-extension-consumer/src/manual.rs.h"
#include "cxx-extension-consumer/src/templates.rs.h"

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
std::function<std::int32_t(std::int32_t)> &closure_slot() {
  static std::function<std::int32_t(std::int32_t)> &slot =
      *new std::function<std::int32_t(std::int32_t)>();
  return slot;
}
} // namespace

void install_closure(std::function<std::int32_t(std::int32_t)> closure) {
  closure_slot() = std::move(closure);
}

std::int32_t invoke_closure(std::int32_t n) {
  return closure_slot() ? closure_slot()(n) : -1;
}

void clear_closure() { closure_slot() = nullptr; }

std::unique_ptr<CxxFunction> make_cxx_function(std::int32_t offset) {
  return std::unique_ptr<CxxFunction>(new CxxFunction(
      [offset](std::int32_t n) -> std::int32_t { return n + offset; }));
}

std::int32_t call_cxx_function(const CxxFunction &function, std::int32_t n) {
  return function.get()(n);
}

std::function<std::int32_t(std::int32_t)> &transform_slot() {
  static std::function<std::int32_t(std::int32_t)> transform;
  return transform;
}

std::int32_t invoke_saved(std::int32_t n) { return transform_slot()(n); }

void clear() { transform_slot() = nullptr; }

} // namespace demo
