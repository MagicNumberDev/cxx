// Hand-written example input; track this file in Git.
#pragma once
#include <cstddef>
#include <cstdint>
#include <expected>
#include <memory>
#include <stdexcept>

namespace expected23 {

// Each tracked std::expected holds exactly one active alternative, so counting
// the active object gives one liveness unit for each C++-owned expected.
inline std::size_t &expected_live_slot() noexcept {
  static std::size_t count = 0;
  return count;
}

inline std::size_t live_expected() noexcept { return expected_live_slot(); }

struct Immobile {
  explicit Immobile(std::int32_t id) noexcept : id_(id) {
    ++expected_live_slot();
  }
  Immobile(const Immobile &) = delete;
  Immobile &operator=(const Immobile &) = delete;
  Immobile(Immobile &&) = delete;
  Immobile &operator=(Immobile &&) = delete;
  ~Immobile() { --expected_live_slot(); }

  std::int32_t id_;
};

struct Failure {
  explicit Failure(std::int32_t code) noexcept : code_(code) {
    ++expected_live_slot();
  }
  Failure(const Failure &) = delete;
  Failure &operator=(const Failure &) = delete;
  Failure(Failure &&) = delete;
  Failure &operator=(Failure &&) = delete;
  ~Failure() { --expected_live_slot(); }

  std::int32_t code_;
};

struct Same {
  explicit Same(std::int32_t id) noexcept : id_(id) {
    ++expected_live_slot();
  }
  Same(const Same &) = delete;
  Same &operator=(const Same &) = delete;
  Same(Same &&) = delete;
  Same &operator=(Same &&) = delete;
  ~Same() { --expected_live_slot(); }

  std::int32_t id_;
};

inline std::int32_t immobile_id(const Immobile &value) noexcept {
  return value.id_;
}

inline std::int32_t failure_code(const Failure &error) noexcept {
  return error.code_;
}

inline std::int32_t same_id(const Same &value) noexcept { return value.id_; }

inline const std::expected<Immobile, Failure> &value_ref() {
  static const std::expected<Immobile, Failure> value(std::in_place, 11);
  return value;
}

inline const std::expected<Immobile, Failure> &error_ref() {
  static const std::expected<Immobile, Failure> error(std::unexpect, 29);
  return error;
}

inline const std::expected<Same, Same> &same_value_ref() {
  static const std::expected<Same, Same> value(std::in_place, 31);
  return value;
}

inline const std::expected<Same, Same> &same_error_ref() {
  static const std::expected<Same, Same> error(std::unexpect, 47);
  return error;
}

inline const std::expected<std::int32_t, std::int32_t> &scalar_value_ref() {
  static const std::expected<std::int32_t, std::int32_t> value(std::in_place,
                                                               41);
  return value;
}

inline const std::expected<std::int32_t, std::int32_t> &scalar_error_ref() {
  static const std::expected<std::int32_t, std::int32_t> error(std::unexpect,
                                                               73);
  return error;
}

inline const Immobile *
value_address(const std::expected<Immobile, Failure> &expected) noexcept {
  return expected.has_value() ? std::addressof(*expected) : nullptr;
}

inline const Failure *
error_address(const std::expected<Immobile, Failure> &expected) noexcept {
  return expected.has_value() ? nullptr : std::addressof(expected.error());
}

inline bool same_immobile_expected(
    const std::expected<Immobile, Failure> &a,
    const std::expected<Immobile, Failure> &b) noexcept {
  return std::addressof(a) == std::addressof(b);
}

inline const Same *
same_value_address(const std::expected<Same, Same> &expected) noexcept {
  return expected.has_value() ? std::addressof(*expected) : nullptr;
}

inline const Same *
same_error_address(const std::expected<Same, Same> &expected) noexcept {
  return expected.has_value() ? nullptr : std::addressof(expected.error());
}

inline bool same_same_expected(const std::expected<Same, Same> &a,
                               const std::expected<Same, Same> &b) noexcept {
  return std::addressof(a) == std::addressof(b);
}

inline const std::int32_t *scalar_address(
    const std::expected<std::int32_t, std::int32_t> &expected) noexcept {
  return expected.has_value() ? std::addressof(*expected)
                              : std::addressof(expected.error());
}

inline std::unique_ptr<std::expected<Immobile, Failure>>
own_immobile(bool has_value, std::int32_t id) {
  if (has_value) {
    return std::make_unique<std::expected<Immobile, Failure>>(std::in_place,
                                                               id);
  }
  return std::make_unique<std::expected<Immobile, Failure>>(std::unexpect, id);
}

inline std::unique_ptr<std::expected<Same, Same>>
own_same(bool has_value, std::int32_t id) {
  if (has_value) {
    return std::make_unique<std::expected<Same, Same>>(std::in_place, id);
  }
  return std::make_unique<std::expected<Same, Same>>(std::unexpect, id);
}

inline const std::expected<Immobile, Failure> &checked(bool has_value,
                                                       bool fail) {
  if (fail) {
    throw std::runtime_error("expected23 rejected");
  }
  return has_value ? value_ref() : error_ref();
}

std::int32_t
rust_classify(const std::expected<Immobile, Failure> &expected) noexcept;
std::int32_t rust_same(const std::expected<Same, Same> &expected) noexcept;

inline std::int32_t call_rust_classify(
    const std::expected<Immobile, Failure> &expected) noexcept {
  return rust_classify(expected);
}

inline std::int32_t
call_rust_same(const std::expected<Same, Same> &expected) noexcept {
  return rust_same(expected);
}

} // namespace expected23
