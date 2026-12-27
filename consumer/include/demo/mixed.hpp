#pragma once
#include "demo/types.hpp"

#include <cstddef>
#include <cstdint>
#include <deque>
#include <memory>
#include <optional>
#include <stdexcept>
#include <string>
#include <type_traits>
#include <utility>
#include <variant>

namespace mixed {

struct Probe;

// Only the unique_ptr moves. Each deque owns one immovable node constructed
// in place, so the existing node counters also track deque destruction.
using Slot = std::optional<demo::OptionalNode>;
static_assert(!std::is_copy_constructible_v<Slot>);
static_assert(!std::is_move_constructible_v<Slot>);
static_assert(!std::is_move_assignable_v<Slot>);
using Values = std::deque<std::variant<std::int64_t, std::string, Slot>>;
using OwnedValues = std::unique_ptr<Values>;
using Business = rust::Result<OwnedValues, rust::Box<Probe>>;

std::uint64_t probe_id(const Probe &probe) noexcept;
Business rust_roundtrip(Business value);
Business rust_throw(Business value);

inline bool valid_shape(const Values &values) noexcept {
  if (values.size() != 5) {
    return false;
  }
  const auto *first = std::get_if<0>(&values[0]);
  const auto *middle = std::get_if<1>(&values[1]);
  const auto *last = std::get_if<0>(&values[2]);
  const auto *full = std::get_if<2>(&values[3]);
  const auto *empty = std::get_if<2>(&values[4]);
  if (first == nullptr || middle == nullptr || last == nullptr ||
      full == nullptr || !*full || (*full)->id() != 53 ||
      empty == nullptr || *empty) {
    return false;
  }
  return middle->size() == 3 && middle->data()[0] == 'a' &&
         middle->data()[1] == '\0' && middle->data()[2] == 'b';
}

inline OwnedValues make_values(std::int64_t first, std::int64_t last) {
  auto values = std::make_unique<Values>();
  values->emplace_back(first);
  values->emplace_back(std::string("a\0b", 3));
  values->emplace_back(last);
  values->emplace_back(std::in_place_index<2>, std::in_place, 53);
  values->emplace_back(std::in_place_index<2>, std::nullopt);
  return values;
}

inline const void *probe_address(const rust::Box<Probe> &probe) noexcept {
  return static_cast<const void *>(probe.operator->());
}

inline void validate_result(const Business &result) {
  if (result.is_ok() == result.is_err()) {
    throw std::logic_error("mixed result has no active branch");
  }
  if (result.is_ok()) {
    const OwnedValues *owned = result.value();
    if (result.error() != nullptr || owned == nullptr || !*owned ||
        !valid_shape(**owned)) {
      throw std::logic_error("mixed result has an invalid ok payload");
    }
    return;
  }
  const rust::Box<Probe> *error = result.error();
  if (result.value() != nullptr || error == nullptr ||
      probe_address(*error) == nullptr || probe_id(**error) == 0) {
    throw std::logic_error("mixed result has an invalid err payload");
  }
}

inline Business preserve(Business value) {
  validate_result(value);
  const bool ok = value.is_ok();
  const Values *values_address = nullptr;
  const void *probe_pointer = nullptr;
  if (ok) {
    values_address = value.value()->get();
  } else {
    probe_pointer = probe_address(*value.error());
  }

  Business moved(std::move(value));
  validate_result(moved);
  if (moved.is_ok() != ok || moved.is_err() == ok) {
    throw std::logic_error("mixed result changed branch while moving");
  }
  if (ok) {
    if (moved.value()->get() != values_address) {
      throw std::logic_error("mixed container changed address while moving");
    }
  } else if (probe_address(*moved.error()) != probe_pointer) {
    throw std::logic_error("mixed Probe changed address while moving");
  }

  Business assigned = Business::ok(make_values(0, 0));
  assigned = std::move(moved);
  validate_result(assigned);
  if (assigned.is_ok() != ok || assigned.is_err() == ok) {
    throw std::logic_error("mixed result changed branch while assigning");
  }
  if (ok) {
    if (assigned.value()->get() != values_address) {
      throw std::logic_error("mixed container changed address while assigning");
    }
  } else if (probe_address(*assigned.error()) != probe_pointer) {
    throw std::logic_error("mixed Probe changed address while assigning");
  }
  return assigned;
}

inline Business make_ok(std::int64_t first, std::int64_t last) {
  return Business::ok(make_values(first, last));
}

inline Business make_err(rust::Box<Probe> probe) {
  return Business::err(std::move(probe));
}

inline std::uint64_t consume_err(Business value) {
  validate_result(value);
  if (!value.is_err()) {
    throw std::logic_error("expected a mixed error");
  }
  return probe_id(**value.error());
}

inline Business roundtrip(Business value) {
  Business moved = preserve(std::move(value));
  Business returned = rust_roundtrip(std::move(moved));
  validate_result(returned);
  return returned;
}

inline bool reenter_borrowed(const Values &values, const std::string &text,
                             const demo::OptionalNode &node) noexcept {
  return valid_shape(values) && std::get_if<1>(&values[1]) == &text &&
         std::addressof(*std::get<2>(values[3])) == &node;
}

inline Business reenter(Business value) {
  return preserve(std::move(value));
}

inline Business throw_before(Business value) {
  (void)value;
  throw std::runtime_error("mixed c++ threw before");
}

inline Business throw_after(Business value) {
  Business returned = rust_roundtrip(std::move(value));
  validate_result(returned);
  throw std::runtime_error("mixed c++ threw after");
}

inline Business call_rust_throw(Business value) {
  validate_result(value);
  return rust_throw(std::move(value));
}

} // namespace mixed
