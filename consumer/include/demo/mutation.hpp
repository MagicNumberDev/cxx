#pragma once
#include <cstddef>
#include <cstdint>
#include <memory>
#include <optional>
#include <vector>

namespace mutation {
struct Session;
struct Resource {
  explicit Resource(std::int32_t id);
  ~Resource();
  std::int32_t id;
};

class Ticket {
public:
  explicit Ticket(std::int32_t id);
  Ticket(const Ticket &) = delete;
  Ticket(Ticket &&) noexcept;
  std::int32_t id() const { return resource->id; }
  void update(std::int32_t value) { resource->id = value; }

private:
  std::unique_ptr<Resource> resource;
};

using Slots = std::vector<std::optional<Ticket>>;
std::unique_ptr<Slots> make_slots(bool fail);
void replace(Slots &slots, const Session &session, std::int32_t id);
void update_first(Slots &slots, std::int32_t id);
void clear_first(Slots &slots);
std::size_t live();
std::size_t moves();
std::size_t drops();
} // namespace mutation
