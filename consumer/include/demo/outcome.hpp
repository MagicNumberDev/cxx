#pragma once
#include "rust/cxx.h"

#include <cassert>
#include <cstdint>
#include <stdexcept>
#include <string>
#include <type_traits>
#include <utility>

namespace outcome {

struct Probe;

using Repeated = rust::Result<std::int32_t, std::int32_t>;
using Status = rust::Result<rust::Unit, rust::String>;
using Buffer = rust::Result<rust::Vec<std::uint8_t>, rust::Arc<std::int64_t>>;
using Branch = rust::Option<std::int32_t>;
using Nested = rust::Option<rust::Result<Branch, Branch>>;
using Owned = rust::Result<rust::Box<Probe>, rust::Box<Probe>>;

static_assert(!std::is_copy_constructible<Repeated>::value,
              "rust::Result must not be copy constructible");
static_assert(!std::is_copy_assignable<Repeated>::value,
              "rust::Result must not be copy assignable");
static_assert(std::is_move_constructible<Repeated>::value,
              "rust::Result must be move constructible");
static_assert(std::is_move_assignable<Repeated>::value,
              "rust::Result must be move assignable");
static_assert(!std::is_copy_constructible<Owned>::value,
              "rust::Result must not copy move-only payloads");
static_assert(std::is_move_constructible<Owned>::value,
              "rust::Result must move move-only payloads");

Repeated rust_same(Repeated) noexcept;
Status rust_status(Status) noexcept;
Buffer rust_buffer(Buffer) noexcept;
Nested rust_nested_missing(Nested) noexcept;
Repeated rust_checked(Repeated) noexcept;
Owned rust_outer(Owned, bool);
Owned rust_owned(Owned) noexcept;

inline Status status(Status value) noexcept {
  Status returned = rust_status(std::move(value));
  return returned.is_ok() ? Status::ok(rust::Unit{}) : std::move(returned);
}

inline Status status_ok() noexcept {
  Status value = Status::err(rust::String{});
  value = rust_status(Status::ok(rust::Unit{}));
  assert(value.is_ok() && !value.is_err());
  assert(value.value() != nullptr && value.error() == nullptr);
  return value;
}

inline Buffer buffer(Buffer value) noexcept {
  return rust_buffer(std::move(value));
}

inline Repeated same(Repeated value) {
  if (value.is_ok()) {
    if (value.value() == nullptr || value.error() != nullptr) {
      throw std::logic_error("invalid ok result");
    }
    Repeated next = Repeated::ok(*value.value() + 10);
    next = rust_same(std::move(next));
    return next;
  }
  if (!value.is_err() || value.value() != nullptr || value.error() == nullptr) {
    throw std::logic_error("invalid err result");
  }
  Repeated next = Repeated::err(*value.error() + 20);
  next = rust_same(std::move(next));
  return next;
}

inline Nested nested_missing(Nested value) noexcept {
  return rust_nested_missing(std::move(value));
}

inline Repeated cxx_checked(Repeated value, bool fail) {
  Repeated returned = rust_checked(std::move(value));
  if (fail) {
    throw std::invalid_argument("cxx checked failure");
  }
  return returned;
}

inline Repeated rust_exception(Owned value, bool fail) {
  try {
    Owned returned = rust_outer(std::move(value), fail);
    if (returned.is_ok()) {
      if (returned.value() == nullptr || returned.error() != nullptr) {
        throw std::logic_error("invalid owned ok result");
      }
      return Repeated::ok(1);
    }
    if (!returned.is_err() || returned.value() != nullptr ||
        returned.error() == nullptr) {
      throw std::logic_error("invalid owned err result");
    }
    return Repeated::err(2);
  } catch (const rust::Error &error) {
    if (std::string(error.what()) != "rust outer failure") {
      throw std::logic_error("unexpected Rust exception");
    }
    return Repeated::err(-7);
  }
}

inline Owned owned(Owned value) noexcept {
  return rust_owned(std::move(value));
}

inline Owned owned_checked(Owned value, bool fail) {
  Owned returned = rust_owned(std::move(value));
  if (returned.is_ok()) {
    if (returned.value() == nullptr || returned.error() != nullptr) {
      throw std::logic_error("invalid owned ok result");
    }
  } else if (!returned.is_err() || returned.value() != nullptr ||
             returned.error() == nullptr) {
    throw std::logic_error("invalid owned err result");
  }
  if (fail) {
    throw std::invalid_argument("owned cxx failure");
  }
  return returned;
}

} // namespace outcome
