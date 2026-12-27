#include "types.h"
#include <cassert>
#include <cstddef>
#include <cstdint>
#include <cstdio>

#ifdef __clang__
#pragma clang diagnostic ignored "-Wdollar-in-identifier-extension"
#endif

extern "C" int live_count();

// Baseline 1.0.206 Rust callback symbol. The C++ side calls the generated
// abi::visit wrapper, which calls this shim with a Point from C++.
extern "C" std::uint32_t abi$cxxbridge1$206$visit(abi::Node const &,
                                                  abi::Point const &point) noexcept {
  assert(point.x == 29);
  assert(point.y == 13);
  return static_cast<std::uint32_t>(point.x + point.y);
}

int main() {
  static_assert(sizeof(abi::Point) == 8, "");
  static_assert(alignof(abi::Point) == 4, "");
  static_assert(offsetof(abi::Point, x) == 0, "");
  static_assert(offsetof(abi::Point, y) == 4, "");

  auto v = abi::nodes();
  assert(v != nullptr && v->size() == 1);
  assert(&abi::first(*v) == &v->front());

  auto owner = abi::own();
  auto shared = abi::shared(*owner);
  auto cloned = shared;
  assert(live_count() == 3);
  v.reset();
  owner.reset();
  shared.reset();
  assert(live_count() == 1);
  cloned.reset();
  assert(live_count() == 0);

  std::puts("C++ cross-link OK");
  return 0;
}
