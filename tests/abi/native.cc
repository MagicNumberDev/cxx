#include "types.h"
#include <cassert>
#include <memory>
#include <vector>

namespace abi {
static int live = 0;

Node::Node() { ++live; }
Node::Node(const Node &) { ++live; }
Node::~Node() { --live; }

std::unique_ptr<std::vector<Node>> nodes() {
  std::unique_ptr<std::vector<Node>> v(new std::vector<Node>(1));
  Point p;
  p.x = 29;
  p.y = 13;
  assert(visit(v->front(), p) == 42);
  return v;
}

const Node &first(const std::vector<Node> &items) { return items.front(); }

std::shared_ptr<Node> shared(const Node &n) {
  return std::shared_ptr<Node>(new Node(n));
}

std::unique_ptr<Node> own() { return std::unique_ptr<Node>(new Node()); }

#ifdef ABI_MIXED
void inspect(const std::optional<Node> &opt) {
  assert(opt.has_value() && live == 1);
}
#endif

extern "C" int live_count() { return live; }
} // namespace abi
