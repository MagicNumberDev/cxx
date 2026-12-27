#include "demo/types.hpp"
// cxx-build places the generated headers under the crate name and the path of
// the bridge source, relative to its include directory.
#include "cxx-extension-consumer/src/manual.rs.h"
#include "cxx-extension-consumer/src/templates.rs.h"

#include <mutex>
#include <new>
#include <stdexcept>
#include <string>
#include <type_traits>
#include <utility>
#include <vector>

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

namespace {
thread_local std::size_t living_owners = 0;
thread_local std::size_t destroyed_owners = 0;
thread_local const void *last_owner_address = nullptr;
thread_local std::size_t owner_calls = 0;

std::uint64_t fnv1a(const std::uint8_t *data, std::size_t length) {
  std::uint64_t hash = 1469598103934665603ULL;
  for (std::size_t i = 0; i < length; ++i) {
    hash ^= data[i];
    hash *= 1099511628211ULL;
  }
  return hash;
}

template <typename T>
class FinalOwner {
public:
  template <typename... Args>
  explicit FinalOwner(Args &&...args) {
    ptr_ = new (bytes_) T(std::forward<Args>(args)...);
  }
  FinalOwner(const FinalOwner &) = delete;
  FinalOwner &operator=(const FinalOwner &) = delete;
  ~FinalOwner() {
    if (ptr_) {
      ptr_->~T();
      ptr_ = nullptr;
    }
  }
  T *get() { return ptr_; }

private:
  alignas(T) unsigned char bytes_[sizeof(T)];
  T *ptr_ = nullptr;
};
} // namespace

LivingOwner::LivingOwner(std::int32_t id) : id_(id), owns_(true) {
  ++living_owners;
  last_owner_address = this;
}

LivingOwner::LivingOwner(LivingOwner &&other) noexcept
    : id_(other.id_), owns_(other.owns_) {
  other.id_ = -1;
  other.owns_ = false;
  last_owner_address = this;
}

LivingOwner &LivingOwner::operator=(LivingOwner &&other) noexcept {
  if (this == &other) {
    return *this;
  }
  // The incoming resource is already counted. Only the displaced one dies.
  if (owns_) {
    --living_owners;
    ++destroyed_owners;
  }
  id_ = std::exchange(other.id_, -1);
  owns_ = std::exchange(other.owns_, false);
  last_owner_address = this;
  return *this;
}

LivingOwner::~LivingOwner() {
  if (owns_) {
    --living_owners;
    ++destroyed_owners;
  }
}

std::size_t LivingOwner::live() { return living_owners; }
std::size_t LivingOwner::destroyed() { return destroyed_owners; }
const void *LivingOwner::last_address() { return last_owner_address; }

void check_owner_moves() {
  const auto live = LivingOwner::live();
  const auto destroyed = LivingOwner::destroyed();
  LivingOwner first(1), second(2);
  auto &alias = first;
  first = std::move(alias);
  if (first.id() != 1 || LivingOwner::live() != live + 2 ||
      LivingOwner::destroyed() != destroyed) {
    throw std::logic_error("self-move changed the owner");
  }
  first = std::move(second);
  if (first.id() != 2 || second.id() != -1 || LivingOwner::live() != live + 1 ||
      LivingOwner::destroyed() != destroyed + 1) {
    throw std::logic_error("move assignment did not release the old owner");
  }
  second = std::move(first);
  if (second.id() != 2 || first.id() != -1 || LivingOwner::live() != live + 1 ||
      LivingOwner::destroyed() != destroyed + 1) {
    throw std::logic_error("move into an empty owner changed the counts");
  }
}

ObserveCodec::Native ObserveCodec::lift(ObserveCodec::Repr value) {
  // The by-value Repr dies before the target runs; returning a view into it
  // would dangle. The token only compares addresses and never dereferences.
  return OwnerView{value.get()};
}

namespace {
// Record the order without allocating in a destructor. Slots are numbered
// by construction order, so a successful call must end in 21.
thread_local char scoped_trace[32];
thread_local std::size_t trace_size = 0;
// A nested call temporarily pushes its own pair. The previous pair must
// still be at its original addresses when the outer lower resumes.
thread_local const OwnerCodec::Storage *active_storage = nullptr;

void record_scoped(char event) noexcept {
  if (trace_size < sizeof(scoped_trace)) {
    scoped_trace[trace_size++] = event;
  }
}
} // namespace

rust::String take_scoped_trace() {
  rust::String trace(scoped_trace, trace_size);
  trace_size = 0;
  return trace;
}

OwnerCodec::Storage::Storage(Repr owner) noexcept
    : value(std::move(*owner)), previous(active_storage),
      position(previous ? previous->position + 1 : 1) {
  active_storage = this;
}

OwnerCodec::Storage::~Storage() noexcept {
  record_scoped(static_cast<char>('0' + position));
  active_storage = previous;
}

OwnerCodec::Storage OwnerCodec::prepare(Repr owner) {
  record_scoped('P');
  if (!owner || owner->id() == -1) {
    throw std::runtime_error("prepare failed");
  }
  return Storage(std::move(owner));
}

OwnerCodec::Native OwnerCodec::view(Storage &storage) {
  record_scoped('V');
  if (storage.value.id() == -2) {
    throw std::runtime_error("view failed");
  }
  return storage.value;
}

const LivingOwner &scoped_pair(const LivingOwner &first, const LivingOwner &second,
                               std::unique_ptr<LivingOwner> tail) {
  record_scoped('T');
  if (!active_storage || !active_storage->previous ||
      &first != &active_storage->previous->value || &second != &active_storage->value ||
      &second != LivingOwner::last_address() || !tail || first.id() != 10 ||
      tail->id() != 30) {
    throw std::logic_error("lost an argument before target");
  }
  if (second.id() == -3) {
    throw std::runtime_error("target failed");
  }
  if (second.id() == 21 && !reenter_scoped_pair()) {
    throw std::logic_error("nested scoped call failed");
  }
  return second;
}

OwnerCodec::Repr OwnerCodec::lower(Native owner) {
  record_scoped('L');
  if (!active_storage || !active_storage->previous ||
      std::addressof(owner) != std::addressof(active_storage->value)) {
    throw std::logic_error("storage moved or destroyed before lower");
  }
  if (owner.id() == -4) {
    throw std::runtime_error("lower failed");
  }
  return make_owner(owner.id());
}

TextCodec::Storage TextCodec::prepare(Repr text) {
  return std::string(text.data() ? text.data() : "", text.size());
}

TextCodec::Native TextCodec::view(Storage &storage) noexcept {
  return TextView{storage.data(), storage.size()};
}

TextView scoped_text(TextView text) noexcept { return text; }

TextKindAlias scoped_text_kind(TextView text) noexcept {
  return text.length == 0 ? TextKind::Empty : TextKind::Nonempty;
}

TextCodec::Repr TextCodec::lower(Native text) {
  return rust::String(text.data, text.length);
}

FailingCounterCodec::Native FailingCounterCodec::lift(FailingCounterCodec::Repr value) {
  if (value == 0) {
    throw std::runtime_error("second lift threw");
  }
  return static_cast<std::int32_t>(value);
}

ThrowingTicketCodec::Repr ThrowingTicketCodec::lower(ThrowingTicketCodec::Native value) {
  (void)value;
  throw std::runtime_error("owner lower threw");
}

std::unique_ptr<LivingOwner> make_owner(std::int32_t id) {
  return std::unique_ptr<LivingOwner>(new LivingOwner(id));
}

std::size_t owner_live() { return living_owners; }
std::size_t owner_destroyed() { return destroyed_owners; }
std::size_t owner_target_calls() { return owner_calls; }

bool observe_codec_target(OwnerView view) {
  ++owner_calls;
  return living_owners == 1 && view.address == last_owner_address;
}

bool observe_codec_throws(OwnerView view) {
  (void)view;
  ++owner_calls;
  throw std::runtime_error("owner target threw");
}

bool observe_pair(OwnerView owner, std::int32_t second) {
  (void)second;
  ++owner_calls;
  return living_owners == 1 && owner.address == last_owner_address;
}

std::int32_t observe_lower_throws(OwnerView view) {
  (void)view;
  ++owner_calls;
  return 1;
}

bool observe_safe_target(OwnerView view) {
  return living_owners == 1 && view.address == last_owner_address;
}

bool observe_safe_throws_target(OwnerView view) {
  (void)view;
  throw std::runtime_error("safe target threw");
}

bool observe_safe(std::unique_ptr<LivingOwner> owner) {
  if (!owner) {
    throw std::invalid_argument("null owner");
  }
  // Construct the storage at its final address and never move it after the
  // view is created. The local owner's destructor releases it on every path.
  FinalOwner<LivingOwner> storage(std::move(*owner));
  owner.reset();
  OwnerView view{storage.get()->address()};
  return observe_safe_target(view);
}

bool observe_safe_throws(std::unique_ptr<LivingOwner> owner) {
  if (!owner) {
    throw std::invalid_argument("null owner");
  }
  FinalOwner<LivingOwner> storage(std::move(*owner));
  owner.reset();
  OwnerView view{storage.get()->address()};
  return observe_safe_throws_target(view);
}

TextReport text_target(TextView view) {
  const auto *bytes = reinterpret_cast<const std::uint8_t *>(view.data);
  TextReport report;
  report.length = static_cast<std::uint32_t>(view.length);
  report.hash = fnv1a(bytes, view.length);
  report.alive = view.length == 0 || view.data != nullptr;
  return report;
}

std::string text_target_copy(TextView view) {
  return std::string(view.data ? view.data : "", view.length);
}

TextReport safe_text_observe(rust::String value) {
  std::string storage(value.data() ? value.data() : "", value.size());
  TextView view{storage.data(), storage.size()};
  return text_target(view);
}

rust::String safe_text_copy(rust::String value) {
  std::string storage(value.data() ? value.data() : "", value.size());
  TextView view{storage.data(), storage.size()};
  std::string copy = text_target_copy(view);
  return rust::String(copy);
}

SliceReport slice_target(ByteView view) {
  SliceReport report;
  report.length = static_cast<std::uint32_t>(view.length);
  report.hash = fnv1a(view.data, view.length);
  report.alive = view.length == 0 || view.data != nullptr;
  return report;
}

SliceReport safe_slice_observe(rust::Slice<const std::uint8_t> slice) {
  std::vector<std::uint8_t> storage(slice.begin(), slice.end());
  ByteView view{storage.data(), storage.size()};
  return slice_target(view);
}

SliceReport safe_vec_observe(rust::Vec<std::uint8_t> value) {
  std::vector<std::uint8_t> storage(value.begin(), value.end());
  ByteView view{storage.data(), storage.size()};
  return slice_target(view);
}

namespace {
// The reentrant codec exercise constructs its own nodes on each worker.
thread_local std::size_t stable_constructions = 0;
thread_local std::size_t stable_copies = 0;
thread_local std::size_t stable_moves = 0;
thread_local std::size_t stable_live = 0;
} // namespace

StableNode::StableNode(std::int32_t id) : id_(id) {
  ++stable_constructions;
  ++stable_live;
}

StableNode::~StableNode() { --stable_live; }

std::size_t StableNode::constructions() { return stable_constructions; }
std::size_t StableNode::copies() { return stable_copies; }
std::size_t StableNode::moves() { return stable_moves; }
std::size_t StableNode::live() { return stable_live; }

std::unique_ptr<StableNode> make_stable_node(std::int32_t id) {
  return std::make_unique<StableNode>(id);
}

const StableNode &select_stable(const MoveOnly &value, std::int32_t key,
                                const Handle<Node> &handle, const StableNode &node) {
  if (key != value.value() || static_cast<std::size_t>(key) != handle.get().id()) {
    throw std::invalid_argument("key mismatch");
  }
  return node; // ReadId must run before the unique_ptr releases this node.
}

std::unique_ptr<OptionalStore> make_optional_store(bool present,
                                                   std::int32_t id) {
  std::unique_ptr<OptionalStore> store(new OptionalStore());
  if (present) {
    store->emplace(id);
  }
  return store;
}

bool optional_same(const OptionalStore &store,
                   const std::optional<StableNode> &opt) {
  return std::addressof(store.get()) == std::addressof(opt);
}

const StableNode *optional_ptr(
    const std::optional<StableNode> &opt) noexcept {
  return opt ? std::addressof(*opt) : nullptr;
}

std::size_t stable_node_constructions() {
  return StableNode::constructions();
}

std::size_t stable_node_copies() { return StableNode::copies(); }

std::size_t stable_node_moves() { return StableNode::moves(); }

std::size_t stable_node_live() { return StableNode::live(); }

namespace {
std::size_t optional_live_nodes = 0;
std::size_t optional_drops = 0;
} // namespace

OptionalNode::OptionalNode(std::int32_t id) : id_(id) {
  ++optional_live_nodes;
}

OptionalNode::OptionalNode(std::int32_t id, bool fail) : OptionalNode(id) {
  if (fail) throw std::runtime_error("in-place construction failed");
}

OptionalNode::~OptionalNode() {
  --optional_live_nodes;
  ++optional_drops;
}

OptionalNode *project_node(std::optional<OptionalNode> &opt) noexcept {
  return opt ? std::addressof(*opt) : nullptr;
}
void reset_node(std::optional<OptionalNode> &opt) noexcept { opt.reset(); }
void emplace_node(std::optional<OptionalNode> &opt, bool fail) {
  opt.emplace(41, fail);
}

using Number = OptIntCodec::Native;
static_assert(std::is_nothrow_move_constructible_v<Number> &&
              std::is_nothrow_move_assignable_v<Number> &&
              std::is_nothrow_swappable_v<Number>);
Number take_number(Number &opt) noexcept { return std::exchange(opt, Number{}); }
Number replace_number(Number &opt, std::int32_t n) noexcept {
  return std::exchange(opt, Number{n});
}
void swap_numbers(Number &a, Number &b) noexcept { a.swap(b); }

std::size_t node_drops() { return optional_drops; }

std::unique_ptr<std::optional<OptionalNode>> own_node(std::uint8_t state) {
  using Opt = std::optional<OptionalNode>;
  if (state == 0) return nullptr;
  if (state == 1) return std::make_unique<Opt>();
  return std::make_unique<Opt>(std::in_place, 17, state == 3);
}

std::unique_ptr<std::optional<std::string>> own_bytes(
    rust::Slice<const std::uint8_t> bytes) {
  return std::make_unique<std::optional<std::string>>(
      std::in_place, reinterpret_cast<const char *>(bytes.data()), bytes.size());
}

std::unique_ptr<std::optional<std::int32_t>> own_number() {
  return std::make_unique<std::optional<std::int32_t>>(42);
}

std::size_t OptionalNode::live() { return optional_live_nodes; }

CxxOptionalStore::CxxOptionalStore(bool has_node, std::int32_t id,
                                   bool has_int, std::int32_t number,
                                   bool has_text, rust::Str text) {
  if (has_node) {
    node_.emplace(id);
  }
  if (has_int) {
    number_ = number;
  }
  if (has_text) {
    text_.emplace(text.data(), text.size());
  }
}

std::unique_ptr<CxxOptionalStore> make_cxx_optional_store(
    bool has_node, std::int32_t id, bool has_int, std::int32_t number,
    bool has_text, rust::Str text) {
  return std::unique_ptr<CxxOptionalStore>(new CxxOptionalStore(
      has_node, id, has_int, number, has_text, text));
}

bool optional_same_node(const CxxOptionalStore &store,
                        const std::optional<OptionalNode> &opt) {
  return std::addressof(store.node()) == std::addressof(opt);
}

bool optional_same_int(const CxxOptionalStore &store,
                       const std::optional<std::int32_t> &opt) {
  return std::addressof(store.number()) == std::addressof(opt);
}

bool optional_same_text(const CxxOptionalStore &store,
                        const std::optional<std::string> &opt) {
  return std::addressof(store.text()) == std::addressof(opt);
}

NodeBatch::NodeBatch(rust::Slice<const std::uint8_t> tags) : slots_(tags.size()) {
  for (std::size_t i = 0; i < tags.size(); ++i) {
    if (tags[i] == 0) continue;
    if (tags[i] == 255) throw std::invalid_argument("invalid node tag");
    slots_[i].emplace(tags[i]);
  }
}

std::unique_ptr<NodeBatch> make_batch(rust::Slice<const std::uint8_t> tags) {
  return std::make_unique<NodeBatch>(tags);
}

std::size_t optional_node_live() { return OptionalNode::live(); }

} // namespace demo

#include "cxx-extension-consumer/src/events.rs.h"
namespace demo {
void deliver(rust::Box<Listener> listener, rust::Slice<const std::uint8_t> first,
             rust::Slice<const std::uint8_t> second) {
  Subscription slot;
  slot.handler = [owner = std::make_shared<rust::Box<Listener>>(std::move(listener))]
                 (const Event &event) { dispatch(**owner, event); };
  // Both Rust buffers are borrowed synchronously. Neither view is retained.
  Event event(slot, {reinterpret_cast<const char *>(first.data()), first.size()},
              {reinterpret_cast<const char *>(second.data()), second.size()});
  event.nested();
}
} // namespace demo
