#pragma once
#include <cstdint>
#include <memory>
#include <string>
#include <optional>
#include <stdexcept>
#include <string_view>
#include <vector>

namespace text {
inline std::unique_ptr<std::u16string> own16(std::u16string_view s) {
  return std::make_unique<std::u16string>(s);
}
inline std::u16string_view borrow16(const std::u16string &s) { return s; }
inline const std::vector<std::optional<std::u32string>> &texts() {
  static const std::vector<std::optional<std::u32string>> data = {
      std::nullopt, std::u32string(U"a\0b", 3)};
  return data;
}
inline std::shared_ptr<std::wstring> shared_wide() {
  return std::make_shared<std::wstring>(L"wide");
}
#ifdef __cpp_char8_t
inline std::unique_ptr<std::u8string> own8() {
  return std::make_unique<std::u8string>(u8"bytes");
}
#endif

std::string_view rust_echo(std::string_view value) noexcept;
std::string_view rust_checked(std::string_view value);

inline std::string_view roundtrip(std::string_view value) {
  return rust_echo(value);
}
inline std::string_view checked(std::string_view value) {
  if (value.empty())
    throw std::invalid_argument("empty");
  return rust_checked(value);
}
inline std::string_view empty() { return {}; }
inline std::u16string_view echo16(std::u16string_view value) { return value; }
inline std::u32string_view echo32(std::u32string_view value) { return value; }
inline std::wstring_view echo_wide(std::wstring_view value) { return value; }
#ifdef __cpp_char8_t
inline std::u8string_view echo8(std::u8string_view value) { return value; }
#endif

inline std::uint16_t select(std::uint16_t) { return 1; }
inline char16_t select(char16_t c) { return c; }
inline char32_t select(char32_t c) { return c; }
inline wchar_t select(wchar_t c) { return c; }
#ifdef __cpp_char8_t
inline char8_t select(char8_t c) { return c; }
#endif

inline const std::vector<std::optional<char16_t>> &units() {
  static const std::vector<std::optional<char16_t>> data = {
      std::nullopt, char16_t(0xd800), u'\0'};
  return data;
}
} // namespace text
