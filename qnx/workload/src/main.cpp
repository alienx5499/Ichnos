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
#include <variant>

#include "ipc.hpp"
#include "markers.hpp"
#include "qnx.hpp"

namespace {

using namespace ichnos;

constexpr int g_low_priority    = 10;
constexpr int g_medium_priority = 20;
constexpr int g_high_priority   = 30;
constexpr int g_main_priority   = 40;

constexpr std::uint64_t g_run_us          = 3'000'000;
constexpr std::uint64_t g_period_us       = 10'000;
constexpr std::uint64_t g_deadline_us     = 5'000;
constexpr std::uint64_t g_high_work_us    = 200;
constexpr std::uint64_t g_low_hold_us     = 2'000;
constexpr std::uint64_t g_low_rest_us     = 3'000;
constexpr std::uint64_t g_medium_burst_us = 25'000;
constexpr std::uint64_t g_medium_rest_us  = 15'000;

enum class lock_e {
    MUTEX,
    SEM,
    IPC
};

struct options_s {
    lock_e lock  = lock_e::MUTEX;
    bool   fixed = false;

    // The run's marker label.
    const char *label() const {
        switch (lock) {
            case lock_e::SEM:
                return "lock=sem";
            case lock_e::IPC:
                return "lock=ipc";
            case lock_e::MUTEX:
                break;
        }
        return fixed ? "mode=fixed" : "mode=bad";
    }
    // ipc names its mode at the end of the run-start line only: TraceEvent cuts
    // strings at 112 bytes and the summary line is close to that.
    const char *suffix() const { return lock != lock_e::IPC ? "" : fixed ? " mode=fixed" : " mode=bad"; }
};

struct stats_s {
    unsigned      loops            = 0;
    unsigned      misses           = 0;
    std::uint64_t max_wake_us      = 0;
    std::uint64_t max_lock_wait_us = 0;
    std::uint64_t max_response_us  = 0;
};

using lock_t = std::variant<mutex_s, semaphore_s, ipc_server_s>;

// Built in place: none of the three can be copied or moved.
lock_t make_lock(const options_s &opts) {
    switch (opts.lock) {
        case lock_e::SEM:
            return lock_t{std::in_place_type<semaphore_s>};
        case lock_e::IPC:
            return lock_t{std::in_place_type<ipc_server_s>, !opts.fixed};
        case lock_e::MUTEX:
            break;
    }
    return lock_t{std::in_place_type<mutex_s>, opts.fixed ? PTHREAD_PRIO_INHERIT : PTHREAD_PRIO_NONE};
}

struct shared_s {
    explicit shared_s(const options_s &opts) : lock_impl(make_lock(opts)) {}
    ipc_server_s *ipc() { return std::get_if<ipc_server_s>(&lock_impl); }
    // With ipc, "lock" is one request to the server and unlock does nothing.
    void lock() {
        if (auto *mutex = std::get_if<mutex_s>(&lock_impl)) {
            mutex->lock();
        } else if (auto *sem = std::get_if<semaphore_s>(&lock_impl)) {
            sem->wait();
        } else {
            std::get<ipc_server_s>(lock_impl).call();
        }
    }
    void unlock() {
        if (auto *mutex = std::get_if<mutex_s>(&lock_impl)) {
            mutex->unlock();
        } else if (auto *sem = std::get_if<semaphore_s>(&lock_impl)) {
            sem->post();
        }
    }
    lock_t            lock_impl;
    std::atomic<bool> running{true};
    stats_s           high;
};

unsigned us_between(std::uint64_t from_ns, std::uint64_t to_ns) {
    return to_ns > from_ns ? static_cast<unsigned>((to_ns - from_ns) / 1000) : 0;
}

void *low_thread(void *arg) {
    auto &shared = *static_cast<shared_s *>(arg);
    pin_to_cpu0();
    if (const ipc_server_s *ipc = shared.ipc()) {
        ipc->serve(g_low_hold_us);
        return nullptr;
    }
    for (unsigned seq = 0; shared.running.load(); ++seq) {
        mark(marker_e::LOCK_REQUEST, role_e::LOW, seq);
        shared.lock();
        mark(marker_e::LOCK_ACQUIRED, role_e::LOW, seq);
        spin_for_us(g_low_hold_us);
        mark(marker_e::LOCK_RELEASED, role_e::LOW, seq);
        shared.unlock();
        sleep_us(g_low_rest_us);
    }
    return nullptr;
}

void *medium_thread(void *arg) {
    auto &shared = *static_cast<shared_s *>(arg);
    pin_to_cpu0();
    while (shared.running.load()) {
        sleep_us(g_medium_rest_us);
        spin_for_us(g_medium_burst_us);
    }
    return nullptr;
}

void *high_thread(void *arg) {
    auto &shared = *static_cast<shared_s *>(arg);
    auto &stats  = shared.high;
    pin_to_cpu0();

    channel_s           channel(_NTO_CHF_PRIVATE);
    const std::uint64_t start_ns = now_ns();
    periodic_timer_s    timer(channel, g_high_priority, start_ns, g_period_us * 1000);

    for (unsigned seq = 1; shared.running.load(); ++seq) {
        channel.wait_pulse();
        const std::uint64_t release_ns = start_ns + seq * g_period_us * 1000;
        const std::uint64_t wake_ns    = now_ns();
        const unsigned      wake_us    = us_between(release_ns, wake_ns);
        mark(marker_e::LOOP_START, seq, wake_us);

        mark(marker_e::LOCK_REQUEST, role_e::HIGH, seq);
        const std::uint64_t request_ns = now_ns();
        shared.lock();
        const std::uint64_t acquired_ns = now_ns();
        mark(marker_e::LOCK_ACQUIRED, role_e::HIGH, seq);
        spin_for_us(g_high_work_us);
        mark(marker_e::LOCK_RELEASED, role_e::HIGH, seq);
        shared.unlock();

        // Deadline counts from wake-up, not ideal release: under QEMU the timer
        // pulse itself jitters by milliseconds, which the app cannot control.
        const unsigned response_us = us_between(wake_ns, now_ns());
        mark(marker_e::LOOP_END, seq, response_us);
        if (response_us > g_deadline_us) {
            mark(marker_e::DEADLINE_MISS, seq, response_us);
            ++stats.misses;
        }
        ++stats.loops;
        stats.max_wake_us      = std::max<std::uint64_t>(stats.max_wake_us, wake_us);
        stats.max_lock_wait_us = std::max<std::uint64_t>(stats.max_lock_wait_us, us_between(request_ns, acquired_ns));
        stats.max_response_us  = std::max<std::uint64_t>(stats.max_response_us, response_us);
    }
    return nullptr;
}

// The options in `--mode bad|fixed [--lock mutex|ipc] | --lock sem`; nothing on bad usage.
std::optional<options_s> parse_args(int argc, char **argv) {
    const char *mode = nullptr;
    const char *lock = "mutex";
    if (argc % 2 == 0) {
        return std::nullopt;
    }
    for (int i = 1; i < argc; i += 2) {
        if (std::strcmp(argv[i], "--mode") == 0) {
            mode = argv[i + 1];
        } else if (std::strcmp(argv[i], "--lock") == 0) {
            lock = argv[i + 1];
        } else {
            return std::nullopt;
        }
    }
    options_s opts;
    if (std::strcmp(lock, "sem") == 0) {
        opts.lock = lock_e::SEM;
    } else if (std::strcmp(lock, "ipc") == 0) {
        opts.lock = lock_e::IPC;
    } else if (std::strcmp(lock, "mutex") != 0) {
        return std::nullopt;
    }
    // --mode is required for the mutex and ipc, and optional (and ignored) for sem.
    opts.fixed = mode != nullptr && std::strcmp(mode, "fixed") == 0;
    if (mode == nullptr ? opts.lock != lock_e::SEM : (!opts.fixed && std::strcmp(mode, "bad") != 0)) {
        return std::nullopt;
    }
    return opts;
}

int usage() {
    (void)std::fprintf(stderr, "usage: ichnos-demo --mode bad|fixed [--lock mutex|ipc] | --lock sem\n");
    return 2;
}

void join(pthread_t thread) {
    if (int err = pthread_join(thread, nullptr)) {
        die("pthread_join", err);
    }
}

}  // namespace

int main(int argc, char **argv) {
    const std::optional<options_s> opts = parse_args(argc, argv);
    if (!opts) {
        return usage();
    }
    const char *label = opts->label();

    // Run main above the workers so thread start-up is not delayed by them.
    set_fifo_priority(g_main_priority);

    shared_s shared(*opts);

    char line[160];
    (void)std::snprintf(line, sizeof line, "ichnos-demo %s period_us=%llu deadline_us=%llu%s", label,
                        static_cast<unsigned long long>(g_period_us), static_cast<unsigned long long>(g_deadline_us),
                        opts->suffix());
    mark(marker_e::RUN_START, line);
    (void)std::printf("%s\n", line);

    const pthread_t low    = start_fifo_thread(low_thread, g_low_priority, &shared);
    const pthread_t medium = start_fifo_thread(medium_thread, g_medium_priority, &shared);
    const pthread_t high   = start_fifo_thread(high_thread, g_high_priority, &shared);

    sleep_us(g_run_us);
    shared.running.store(false);
    join(high);
    join(medium);
    if (const ipc_server_s *ipc = shared.ipc()) {
        ipc->stop();
    }
    join(low);

    const stats_s &s = shared.high;
    (void)std::snprintf(line, sizeof line,
                        "ichnos-demo %s loops=%u misses=%u max_wake_us=%llu max_lock_wait_us=%llu max_response_us=%llu",
                        label, s.loops, s.misses, static_cast<unsigned long long>(s.max_wake_us),
                        static_cast<unsigned long long>(s.max_lock_wait_us),
                        static_cast<unsigned long long>(s.max_response_us));
    mark(marker_e::RUN_SUMMARY, line);
    (void)std::printf("%s\n", line);
    return 0;
}
