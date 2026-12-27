#pragma once

#include "rust/cxx.h"

#include <atomic>
#include <cstddef>
#include <thread>
#include <vector>

namespace arc_threads {
struct Payload;

bool check_thread(rust::Arc<Payload> arc, rust::Weak<Payload> weak) noexcept;

inline std::size_t cpp_threads(rust::Arc<Payload> arc, rust::Weak<Payload> weak,
                               std::size_t threads, std::size_t iterations) {
  std::atomic<std::size_t> ready{0};
  std::atomic<std::size_t> checked{0};
  auto run = [&](rust::Arc<Payload> owner,
                 rust::Weak<Payload> observer) noexcept {
    // Start together, with each worker holding its own pair of handles.
    ready.fetch_add(1);
    while (ready.load() < threads) {
      std::this_thread::yield();
    }
    for (std::size_t i = 0; i < iterations; ++i) {
      rust::Arc<Payload> copy = owner;
      rust::Weak<Payload> watcher = observer;
      auto upgraded = watcher.upgrade();
      const auto *held = upgraded.as_ref();
      if (!held || held->get() != copy.get() || copy.get() != owner.get() ||
          !check_thread(*held, copy.downgrade())) {
        return;
      }
      checked.fetch_add(1, std::memory_order_relaxed);
    }
  };

  std::vector<std::thread> workers;
  workers.reserve(threads);
  auto join_all = [&] {
    for (auto &worker : workers) {
      worker.join();
    }
  };
  try {
    for (std::size_t i = 0; i < threads; ++i) {
      workers.emplace_back(run, arc, weak);
    }
  } catch (...) {
    // Release the waiting workers even if thread creation failed partway.
    ready.store(threads);
    join_all();
    throw;
  }
  join_all();
  return checked.load(std::memory_order_relaxed);
}
} // namespace arc_threads
