#pragma once
#include <cstdint>
#include <memory>
#include <optional>
#include <string>
#include <vector>

namespace nesting {
class Anchor {
public:
  explicit Anchor(std::int32_t id) : id_(id) {}
  Anchor(const Anchor &) = delete;
  Anchor(Anchor &&) = delete;
  std::int32_t id() const { return id_; }
  // A projection must obtain the actual address, bypassing operator&.
  const Anchor *operator&() const = delete;

private:
  std::int32_t id_;
};

template <class T>
struct Wrapper {
  T item;
};
using List = std::vector<std::optional<Anchor>>;
using Matrix = std::vector<std::vector<std::int32_t>>;
using Deep = std::optional<std::vector<std::optional<Anchor>>>;
using Handle = std::shared_ptr<Anchor>;
using Owner = std::unique_ptr<Anchor>;
using Entry = Wrapper<std::optional<std::int32_t>>;
struct Data {
  std::string text = "abc";
  Matrix matrix{{1, 2}, {}, {3}};
  std::optional<std::optional<std::int32_t>> empty{std::in_place};
  std::optional<std::optional<std::int32_t>> full{12};
  Deep deep{std::in_place, 2};
  std::vector<Owner> owners;
  std::optional<Owner> single;
  std::vector<Handle> shares;
  std::vector<std::weak_ptr<Anchor>> watchers;
  std::optional<Handle> shared;
  std::vector<std::optional<Handle>> states;
  std::vector<Entry> entries{{{15}}, {std::nullopt}};
  Data() {
    (*deep)[1].emplace(6);
    owners.push_back(nullptr);
    owners.push_back(std::make_unique<Anchor>(7));
    single.emplace(std::make_unique<Anchor>(8));
    shared.emplace(std::make_shared<Anchor>(9));
    shares.push_back(*shared);
    watchers = {std::weak_ptr<Anchor>(), *shared};
    states = {std::nullopt, Handle(), *shared};
  }
};
inline std::unique_ptr<Data> create() { return std::make_unique<Data>(); }
inline List &list_mut(Data &d) { return *d.deep; }
inline std::size_t list_len(const List &list) { return list.size(); }
inline const Handle &pointer_ref(const Data &d) { return *d.shared; }
inline bool points_to(const Handle &p) { return p && p->id() == 9; }
inline std::string &text_mut(Data &d) { return d.text; }
inline std::size_t text_len(const std::string &s) { return s.size(); }
inline const Entry &entry_ref(const Data &d) { return d.entries.front(); }
inline std::int32_t entry_value(const Entry &e) { return *e.item; }
inline const Matrix &matrix(const Data &d) { return d.matrix; }
inline const std::optional<std::optional<std::int32_t>> &nested(const Data &d,
                                                                bool full) {
  return full ? d.full : d.empty;
}
inline const Deep &deep(const Data &d) { return d.deep; }
inline const Anchor *address(const Data &d) {
  return std::addressof((*d.deep)[1].value());
}
inline bool same(const Data &d, const Deep &v) { return &v == &d.deep; }
inline const std::vector<Owner> &owners(const Data &d) { return d.owners; }
inline const std::optional<Owner> &single(const Data &d) { return d.single; }
inline const std::vector<Handle> &shares(const Data &d) { return d.shares; }
inline const std::vector<std::weak_ptr<Anchor>> &watchers(const Data &d) {
  return d.watchers;
}
inline const std::optional<Handle> &shared(const Data &d) { return d.shared; }
inline const std::vector<std::optional<Handle>> &states(const Data &d) {
  return d.states;
}
inline std::size_t count(const Data &d) { return d.shared->use_count(); }
inline const std::vector<Entry> &entries(const Data &d) { return d.entries; }
inline const std::optional<std::int32_t> &item(const Entry &e) {
  return e.item;
}
inline std::unique_ptr<Deep> owned() {
  auto v = std::make_unique<Deep>(std::in_place, 2);
  (**v)[1].emplace(11);
  return v;
}
inline std::shared_ptr<List> share_list() {
  auto v = std::make_shared<List>(1);
  (*v)[0].emplace(16);
  return v;
}
inline std::weak_ptr<List> weak_list(const std::shared_ptr<List> &v) {
  return v;
}
using Numbers = std::vector<std::int32_t>;
inline std::shared_ptr<Numbers> share_numbers() {
  return std::make_shared<Numbers>(2, 23);
}
inline std::weak_ptr<Numbers> weak_numbers(const std::shared_ptr<Numbers> &v) {
  return v;
}
inline std::unique_ptr<std::optional<std::vector<std::int32_t>>> integers() {
  return std::make_unique<std::optional<std::vector<std::int32_t>>>(
      std::in_place, 3, 4);
}
inline std::shared_ptr<Entry> share_entry() {
  auto entry = std::make_shared<Entry>();
  entry->item.emplace(19);
  return entry;
}
} // namespace nesting
