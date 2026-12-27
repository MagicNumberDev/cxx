#pragma once
#include <cstddef>
#include <cstdint>
#include <memory>
#include <optional>
#include <vector>

namespace abi {
struct Node {
  Node();
  Node(const Node &);
  ~Node();
};
void inspect(const std::optional<Node> &opt);
std::unique_ptr<std::vector<Node>> nodes();
const Node &first(const std::vector<Node> &items);
std::shared_ptr<Node> shared(const Node &n);
std::unique_ptr<Node> own();
} // namespace abi

#include "cxx_bridge.generated.h"

static_assert(sizeof(abi::Point) == 2 * sizeof(std::int32_t), "");
static_assert(alignof(abi::Point) == alignof(std::int32_t), "");
static_assert(offsetof(abi::Point, x) == 0, "");
static_assert(offsetof(abi::Point, y) == sizeof(std::int32_t), "");
