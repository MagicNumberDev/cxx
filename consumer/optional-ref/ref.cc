#include <optional>
#if !defined(__cpp_lib_optional) || __cpp_lib_optional < 202506L
#error "optional reference sample requires __cpp_lib_optional >= 202506L"
#else
#include <cstdint>
#include <memory>
#include <type_traits>

namespace {
using Ref = std::optional<const std::int32_t &>;
static_assert(!std::is_constructible_v<Ref, std::int32_t &&>);

constexpr bool check_rebinding() {
  int a = 1, b = 2;
  std::optional<int &> first(a);
  const auto copy = first;
  first = b;
  *copy = 3;
  return &*first == &b && &*copy == &a && a == 3 && b == 2;
}
static_assert(check_rebinding());

// The real native overload takes and returns optional references by value.
Ref choose(Ref a, Ref b) noexcept { return a ? a : b; }
Ref borrow(const std::int32_t *ptr) noexcept {
  if (ptr) return Ref(*ptr);
  return std::nullopt;
}
} // namespace

#ifdef _WIN32
#define EXPORT __declspec(dllexport)
#else
#define EXPORT
#endif
extern "C" EXPORT const std::int32_t *choose_ref(const std::int32_t *a,
                                                 const std::int32_t *b) noexcept {
  Ref (*native)(Ref, Ref) noexcept = choose;
  Ref result = native(borrow(a), borrow(b));
  return result ? std::addressof(*result) : nullptr;
}
#endif
