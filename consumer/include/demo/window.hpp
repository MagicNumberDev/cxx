#pragma once
#include <cstdint>
#include <memory>
#include <optional>
#include <vector>

namespace extension_test {
// A synthetic two-element container. The bridge knows neither its offsets nor
// the representation of either element. All specializations use this accessor.
template <class T>
class Window {
public:
  T &selected() { return slots_[index_]; }
  const T &selected() const { return slots_[index_]; }

private:
  unsigned index_ = 1;
  T slots_[2]{};
};

template <class T>
const T &selected(const Window<T> &window) {
  return window.selected();
}

struct Cell {
  explicit Cell(std::int32_t value) : value(value) {}
  Cell(const Cell &) = delete;
  Cell(Cell &&) = delete;
  std::int32_t value;
};
using Column = std::vector<std::optional<Cell>>;
using Page = Window<Column>;
using Book = Window<Page>;
using Shelf = std::vector<std::optional<Book>>;
inline std::unique_ptr<Shelf> shelf() {
  auto s = std::make_unique<Shelf>(2);
  auto &col = s->at(1).emplace().selected().selected();
  col = Column(3);
  col.at(2).emplace(77);
  return s;
}
inline const Cell *original(const Shelf &s) {
  return std::addressof(s.at(1)->selected().selected().at(2).value());
}
inline std::int32_t read_cell(const Cell &c) { return c.value; }
} // namespace extension_test
