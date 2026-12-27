// The C++ side of the demo: a class template, and free functions that hand out
// and take back instances of it.
#pragma once
#include <cstdint>
#include <cstddef>
#include <functional>
#include <memory>
#include <optional>
#include <stdexcept>
#include <string>
#include <utility>
#include <vector>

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

// These diagnostics count owned resources per thread. Each worker constructs,
// moves and destroys its own LivingOwners. OwnerView is an inert address token.
class LivingOwner {
public:
  explicit LivingOwner(std::int32_t id);
  LivingOwner(const LivingOwner &) = delete;
  LivingOwner &operator=(const LivingOwner &) = delete;
  LivingOwner(LivingOwner &&other) noexcept;
  LivingOwner &operator=(LivingOwner &&other) noexcept;
  ~LivingOwner();
  std::int32_t id() const { return id_; }
  const void *address() const { return this; }
  static std::size_t live();
  static std::size_t destroyed();
  static const void *last_address();

private:
  std::int32_t id_;
  bool owns_;
};

struct OwnerView {
  const void *address;
};

// Consuming lift: correctly moves ownership into a Native that owns its
// data, but unsafe when Native is a view into the lifted Repr.
struct ObserveCodec {
  using Native = OwnerView;
  using Repr = std::unique_ptr<LivingOwner>;
  static Native lift(Repr value);
};

// #[cxx_arg(name = first, via = demo::OwnerCodec::CxxScoped, scoped)]
// Only the trailing scoped flag selects prepare/view. The codec can have
// any name (CxxScoped is just an alias here). Without the flag, the bridge
// still calls lift(Repr). The scoped bridge takes all transferred inputs, calls
// prepare(Repr) in parameter order and only then calls view(Storage &) on
// each final local. Never let a view point into a prepare parameter or a
// moved temporary. Returning Storage by value requires a viable transfer on
// C++11. This C++17 example also tests guaranteed elision for immovable storage.
//
// Native can be a value view or an lvalue reference. The callee must not
// retain, invalidate or asynchronously capture it. lower must produce an
// independent Repr before the last storage is destroyed. Specify lower with
// #[cxx_return(via = demo::OwnerCodec)]. Rust receives an owned Result<T>.
// Input takeover, local destruction and final transfer must be nonthrowing.
// The default outer Result channel catches std::exception from conversions
// and the target. All views unwind before the scoped storage is released.
struct OwnerCodec {
  using CxxScoped = OwnerCodec;
  using Repr = std::unique_ptr<LivingOwner>;
  using Native = const LivingOwner &;
  struct Storage {
    explicit Storage(Repr owner) noexcept;
    Storage(const Storage &) = delete;
    Storage &operator=(const Storage &) = delete;
    ~Storage() noexcept;
    LivingOwner value;
    const Storage *previous;
    std::size_t position;
  };
  static Storage prepare(Repr owner);
  static Native view(Storage &storage);
  static Repr lower(Native owner);
};

const LivingOwner &scoped_pair(const LivingOwner &first, const LivingOwner &second,
                               std::unique_ptr<LivingOwner> tail);
rust::String take_scoped_trace();
void check_owner_moves();

// This argument-only codec moves just the pointer. Even an immovable T
// can be viewed at the address where the caller constructed it.
template <typename T>
struct ScopedOwner {
  using Repr = std::unique_ptr<T>;
  using Storage = Repr;
  using Native = const T &;
  static Storage prepare(Repr owner) {
    if (!owner) {
      throw std::invalid_argument("null scoped owner");
    }
    return owner;
  }
  static Native view(Storage &owner) noexcept { return *owner; }
};

// Exercise the same storage stack and failure injection as the non-template
// bridge. This specialization moves the pointee into its final storage.
template <>
struct ScopedOwner<LivingOwner> {
  using Repr = OwnerCodec::Repr;
  using Storage = OwnerCodec::Storage;
  using Native = OwnerCodec::Native;
  static Storage prepare(Repr owner) {
    return OwnerCodec::prepare(std::move(owner));
  }
  static Native view(Storage &storage) { return OwnerCodec::view(storage); }
};

// An ordinary argument-only adapter and a return-only projection. Neither
// requires the reverse operation, even when used with multiple scoped inputs.
template <typename C>
struct Positive {
  using Repr = typename C::Repr;
  using Native = typename C::Native;
  static Native lift(Repr input) {
    Native value = C::lift(std::move(input));
    if (value <= 0) {
      throw std::invalid_argument("nonpositive key");
    }
    return value;
  }
};

template <typename T>
struct ReadId {
  using Native = const T &;
  using Repr = std::int32_t;
  static Repr lower(Native node) {
    const auto id = node.id();
    if (id < 0) {
      throw std::invalid_argument("negative node id");
    }
    return id;
  }
};

struct FailingCounterCodec {
  using Native = std::int32_t;
  using Repr = std::uint32_t;
  static Native lift(Repr value);
};

struct ThrowingTicketCodec {
  using Native = std::int32_t;
  using Repr = std::uint32_t;
  static Repr lower(Native value);
};

std::unique_ptr<LivingOwner> make_owner(std::int32_t id);
std::size_t owner_live();
std::size_t owner_destroyed();
std::size_t owner_target_calls();
bool observe_codec_target(OwnerView view);
bool observe_codec_throws(OwnerView view);
bool observe_pair(OwnerView owner, std::int32_t second);
std::int32_t observe_lower_throws(OwnerView view);
bool observe_safe_target(OwnerView view);
bool observe_safe_throws_target(OwnerView view);
bool observe_safe(std::unique_ptr<LivingOwner> owner);
bool observe_safe_throws(std::unique_ptr<LivingOwner> owner);

// A view over borrowed characters or bytes. The safe shims construct their
// storage at its final address, create the view, call the original target,
// and copy any result before releasing storage.
struct TextView {
  const char *data;
  std::size_t length;
};

struct TextCodec {
  using Repr = rust::String;
  using Storage = std::string;
  using Native = TextView;
  static Storage prepare(Repr text);
  static Native view(Storage &storage) noexcept;
  static Repr lower(Native text);
};
TextView scoped_text(TextView text) noexcept;

enum class TextKind : std::uint8_t { Empty, Nonempty };
using TextKindAlias = const TextKind;
TextKindAlias scoped_text_kind(TextView text) noexcept;

struct ByteView {
  const std::uint8_t *data;
  std::size_t length;
};

struct TextReport;
struct SliceReport;

TextReport text_target(TextView view);
std::string text_target_copy(TextView view);
TextReport safe_text_observe(rust::String value);
rust::String safe_text_copy(rust::String value);
SliceReport slice_target(ByteView view);
SliceReport safe_slice_observe(rust::Slice<const std::uint8_t> slice);
SliceReport safe_vec_observe(rust::Vec<std::uint8_t> value);

// O2a: a named instance of std::optional for an element that can neither be
// copied nor moved. The container is owned by OptionalStore and only borrowed
// by the bridge. Reads must not copy, move, construct or reallocate the
// element.
class StableNode {
public:
  explicit StableNode(std::int32_t id);
  StableNode(const StableNode &) = delete;
  StableNode &operator=(const StableNode &) = delete;
  StableNode(StableNode &&) = delete;
  StableNode &operator=(StableNode &&) = delete;
  ~StableNode();
  std::int32_t id() const { return id_; }
  static std::size_t constructions();
  static std::size_t copies();
  static std::size_t moves();
  static std::size_t live();

private:
  std::int32_t id_;
};

std::unique_ptr<StableNode> make_stable_node(std::int32_t id);
const StableNode &select_stable(const MoveOnly &value, std::int32_t key,
                                const Handle<Node> &handle, const StableNode &node);

class OptionalStore {
public:
  OptionalStore() = default;
  const std::optional<StableNode> &get() const { return opt; }
  void emplace(std::int32_t id) { opt.emplace(id); }
  void reset() { opt.reset(); }

private:
  std::optional<StableNode> opt;
};

std::unique_ptr<OptionalStore> make_optional_store(bool present,
                                                   std::int32_t id);
bool optional_same(const OptionalStore &store,
                   const std::optional<StableNode> &opt);
const StableNode *optional_ptr(const std::optional<StableNode> &opt) noexcept;
std::size_t stable_node_constructions();
std::size_t stable_node_copies();
std::size_t stable_node_moves();
std::size_t stable_node_live();

// O2b: element types for the built-in CxxOptional<T>, including an immovable
// opaque class that can only be constructed in place by C++.
class OptionalNode {
public:
  explicit OptionalNode(std::int32_t id);
  OptionalNode(std::int32_t id, bool fail);
  void update(std::int32_t id) noexcept { id_ = id; }
  OptionalNode(const OptionalNode &) = delete;
  OptionalNode(OptionalNode &&) = delete;
  OptionalNode &operator=(const OptionalNode &) = delete;
  OptionalNode &operator=(OptionalNode &&) = delete;
  ~OptionalNode();
  std::int32_t id() const { return id_; }
  static std::size_t live();

private:
  std::int32_t id_;
};

class CxxOptionalStore {
public:
  CxxOptionalStore(bool has_node, std::int32_t id, bool has_int,
                   std::int32_t number, bool has_text,
                   rust::Str text);
  const std::optional<OptionalNode> &node() const { return node_; }
  const std::optional<std::int32_t> &number() const { return number_; }
  const std::optional<std::string> &text() const { return text_; }

private:
  std::optional<OptionalNode> node_;
  std::optional<std::int32_t> number_;
  std::optional<std::string> text_;
};

std::unique_ptr<CxxOptionalStore> make_cxx_optional_store(
    bool has_node, std::int32_t id, bool has_int, std::int32_t number,
    bool has_text, rust::Str text);
bool optional_same_node(const CxxOptionalStore &store,
                        const std::optional<OptionalNode> &opt);
bool optional_same_int(const CxxOptionalStore &store,
                       const std::optional<std::int32_t> &opt);
bool optional_same_text(const CxxOptionalStore &store,
                        const std::optional<std::string> &opt);
// Final size is fixed before constructing any immovable elements. There is
// no mutator that can invalidate a reference by growing the vector.
class NodeBatch {
public:
  explicit NodeBatch(rust::Slice<const std::uint8_t> tags);
  const std::vector<std::optional<OptionalNode>> &slots() const {
    return slots_;
  }
  std::size_t size() const noexcept { return slots_.size(); }
  const std::optional<OptionalNode> &at(std::size_t i) const {
    return slots_.at(i);
  }

private:
  std::vector<std::optional<OptionalNode>> slots_;
};
std::unique_ptr<NodeBatch> make_batch(rust::Slice<const std::uint8_t> tags);
std::size_t optional_node_live();
std::size_t node_drops();
OptionalNode *project_node(std::optional<OptionalNode> &) noexcept;
void reset_node(std::optional<OptionalNode> &) noexcept;
void emplace_node(std::optional<OptionalNode> &, bool);
OptIntCodec::Native take_number(OptIntCodec::Native &) noexcept;
OptIntCodec::Native replace_number(OptIntCodec::Native &, std::int32_t) noexcept;
void swap_numbers(OptIntCodec::Native &, OptIntCodec::Native &) noexcept;
std::unique_ptr<std::optional<OptionalNode>> own_node(std::uint8_t state);
std::unique_ptr<std::optional<std::int32_t>> own_number();
std::unique_ptr<std::optional<std::string>> own_bytes(rust::Slice<const std::uint8_t>);

} // namespace demo
