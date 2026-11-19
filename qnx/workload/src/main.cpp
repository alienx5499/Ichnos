/*
 * Copyright (c) 2026, Prabal Patra. All rights reserved.
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

// ichnos-demo: a three-thread priority inversion on QNX, with a periodic
// control loop whose deadlines a host tool can check from a tracelogger capture.
//
//   low    (prio 10) takes the shared mutex and works while holding it
//   medium (prio 20) wakes periodically and burns CPU without touching the mutex
//   high   (prio 30) control loop: timer pulse every 10 ms, then needs the mutex
//
// All three are pinned to CPU 0 so they really compete. With --mode bad the
// mutex has no priority inheritance: when medium preempts low while low holds
// the mutex, high waits for medium's whole burst. With --mode fixed low is
// boosted to high's priority and the wait shrinks to low's critical section.
// With --lock sem a binary semaphore replaces the mutex. A semaphore has no
// owner, so there is nobody to boost and --mode changes nothing.
// With --lock ipc low is a message-passing server and high sends it a message
// in place of taking the mutex; --mode bad gives the server's channel
// _NTO_CHF_FIXED_PRIORITY, --mode fixed lets the server inherit high's priority.

#include <pthread.h>

#include <algorithm>
#include <atomic>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <optional>

#include "ipc.hpp"
#include "markers.hpp"
#include "qnx.hpp"

namespace {

using namespace ichnos;

constexpr int kLowPriority    = 10;
constexpr int kMediumPriority = 20;
constexpr int kHighPriority   = 30;
constexpr int kMainPriority   = 40;

constexpr std::uint64_t kRunUs         = 3'000'000;
constexpr std::uint64_t kPeriodUs      = 10'000;
constexpr std::uint64_t kDeadlineUs    = 5'000;
constexpr std::uint64_t kHighWorkUs    = 200;
constexpr std::uint64_t kLowHoldUs     = 2'000;
constexpr std::uint64_t kLowRestUs     = 3'000;
constexpr std::uint64_t kMediumBurstUs = 25'000;
constexpr std::uint64_t kMediumRestUs  = 15'000;

struct Stats {
    unsigned      loops            = 0;
    unsigned      misses           = 0;
    std::uint64_t max_wake_us      = 0;
    std::uint64_t max_lock_wait_us = 0;
    std::uint64_t max_response_us  = 0;
};

struct Shared {
    Shared(int protocol, bool use_sem) : mutex(protocol), use_sem(use_sem) {}
    // With ipc set, "lock" is one request to the server and unlock does nothing.
    void lock() {
        if (ipc) {
            ipc->call();
        } else if (use_sem) {
            sem.wait();
        } else {
            mutex.lock();
        }
    }
    void unlock() {
        if (ipc) return;
        if (use_sem) {
            sem.post();
        } else {
            mutex.unlock();
        }
    }
    Mutex                    mutex;
    Semaphore                sem;
    std::optional<IpcServer> ipc;
    const bool               use_sem;
    std::atomic<bool>        running{true};
    Stats                    high;
};

unsigned us_between(std::uint64_t from_ns, std::uint64_t to_ns) {
    return to_ns > from_ns ? static_cast<unsigned>((to_ns - from_ns) / 1000) : 0;
}

void *low_thread(void *arg) {
    auto &shared = *static_cast<Shared *>(arg);
    pin_to_cpu0();
    if (shared.ipc) {
        shared.ipc->serve(kLowHoldUs);
        return nullptr;
    }
    for (unsigned seq = 0; shared.running.load(); ++seq) {
        mark(Marker::LockRequest, Role::Low, seq);
        shared.lock();
        mark(Marker::LockAcquired, Role::Low, seq);
        spin_for_us(kLowHoldUs);
        mark(Marker::LockReleased, Role::Low, seq);
        shared.unlock();
        sleep_us(kLowRestUs);
    }
    return nullptr;
}

void *medium_thread(void *arg) {
    auto &shared = *static_cast<Shared *>(arg);
    pin_to_cpu0();
    while (shared.running.load()) {
        sleep_us(kMediumRestUs);
        spin_for_us(kMediumBurstUs);
    }
    return nullptr;
}

void *high_thread(void *arg) {
    auto &shared = *static_cast<Shared *>(arg);
    auto &stats  = shared.high;
    pin_to_cpu0();

    Channel             channel;
    const std::uint64_t start_ns = now_ns();
    PeriodicTimer       timer(channel, kHighPriority, start_ns, kPeriodUs * 1000);

    for (unsigned seq = 1; shared.running.load(); ++seq) {
        channel.wait_pulse();
        const std::uint64_t release_ns = start_ns + seq * kPeriodUs * 1000;
        const std::uint64_t wake_ns    = now_ns();
        const unsigned      wake_us    = us_between(release_ns, wake_ns);
        mark(Marker::LoopStart, seq, wake_us);

        mark(Marker::LockRequest, Role::High, seq);
        const std::uint64_t request_ns = now_ns();
        shared.lock();
        const std::uint64_t acquired_ns = now_ns();
        mark(Marker::LockAcquired, Role::High, seq);
        spin_for_us(kHighWorkUs);
        mark(Marker::LockReleased, Role::High, seq);
        shared.unlock();

        // Deadline counts from wake-up, not ideal release: under QEMU the timer
        // pulse itself jitters by milliseconds, which the app cannot control.
        const unsigned response_us = us_between(wake_ns, now_ns());
        mark(Marker::LoopEnd, seq, response_us);
        if (response_us > kDeadlineUs) {
            mark(Marker::DeadlineMiss, seq, response_us);
            ++stats.misses;
        }
        ++stats.loops;
        stats.max_wake_us      = std::max<std::uint64_t>(stats.max_wake_us, wake_us);
        stats.max_lock_wait_us = std::max<std::uint64_t>(stats.max_lock_wait_us, us_between(request_ns, acquired_ns));
        stats.max_response_us  = std::max<std::uint64_t>(stats.max_response_us, response_us);
    }
    return nullptr;
}

struct Options {
    bool use_sem = false;
    bool use_ipc = false;
    bool fixed   = false;

    // The run's marker label.
    const char *label() const {
        return use_sem ? "lock=sem" : use_ipc ? "lock=ipc" : fixed ? "mode=fixed" : "mode=bad";
    }
    // ipc names its mode at the end of the run-start line only: TraceEvent cuts
    // strings at 112 bytes and the summary line is close to that.
    const char *suffix() const { return !use_ipc ? "" : fixed ? " mode=fixed" : " mode=bad"; }
};

// The options in `--mode bad|fixed [--lock mutex|ipc] | --lock sem`; nothing on bad usage.
std::optional<Options> parse_args(int argc, char **argv) {
    const char *mode = nullptr;
    const char *lock = "mutex";
    if (argc % 2 == 0) return std::nullopt;
    for (int i = 1; i < argc; i += 2) {
        if (std::strcmp(argv[i], "--mode") == 0) {
            mode = argv[i + 1];
        } else if (std::strcmp(argv[i], "--lock") == 0) {
            lock = argv[i + 1];
        } else {
            return std::nullopt;
        }
    }
    Options opts;
    opts.use_sem = std::strcmp(lock, "sem") == 0;
    opts.use_ipc = std::strcmp(lock, "ipc") == 0;
    if (!opts.use_sem && !opts.use_ipc && std::strcmp(lock, "mutex") != 0) return std::nullopt;
    // --mode is required for the mutex and ipc, and optional (and ignored) for sem.
    opts.fixed = mode != nullptr && std::strcmp(mode, "fixed") == 0;
    if (mode == nullptr ? !opts.use_sem : (!opts.fixed && std::strcmp(mode, "bad") != 0)) return std::nullopt;
    return opts;
}

int usage() {
    std::fprintf(stderr, "usage: ichnos-demo --mode bad|fixed [--lock mutex|ipc] | --lock sem\n");
    return 2;
}

}  // namespace

int main(int argc, char **argv) {
    const std::optional<Options> opts = parse_args(argc, argv);
    if (!opts) return usage();
    const char *label = opts->label();

    // Run main above the workers so thread start-up is not delayed by them.
    set_fifo_priority(kMainPriority);

    Shared shared(opts->fixed ? PTHREAD_PRIO_INHERIT : PTHREAD_PRIO_NONE, opts->use_sem);
    if (opts->use_ipc) shared.ipc.emplace(!opts->fixed);

    char line[160];
    std::snprintf(line, sizeof line, "ichnos-demo %s period_us=%llu deadline_us=%llu%s", label,
                  static_cast<unsigned long long>(kPeriodUs), static_cast<unsigned long long>(kDeadlineUs),
                  opts->suffix());
    mark(Marker::RunStart, line);
    std::printf("%s\n", line);

    const pthread_t low    = start_fifo_thread(low_thread, kLowPriority, &shared);
    const pthread_t medium = start_fifo_thread(medium_thread, kMediumPriority, &shared);
    const pthread_t high   = start_fifo_thread(high_thread, kHighPriority, &shared);

    sleep_us(kRunUs);
    shared.running.store(false);
    pthread_join(high, nullptr);
    pthread_join(medium, nullptr);
    if (shared.ipc) shared.ipc->stop();
    pthread_join(low, nullptr);

    const Stats &s = shared.high;
    std::snprintf(line, sizeof line,
                  "ichnos-demo %s loops=%u misses=%u max_wake_us=%llu max_lock_wait_us=%llu max_response_us=%llu",
                  label, s.loops, s.misses, static_cast<unsigned long long>(s.max_wake_us),
                  static_cast<unsigned long long>(s.max_lock_wait_us),
                  static_cast<unsigned long long>(s.max_response_us));
    mark(Marker::RunSummary, line);
    std::printf("%s\n", line);
    return 0;
}
