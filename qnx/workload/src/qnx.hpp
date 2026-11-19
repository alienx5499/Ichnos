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

// Thin wrappers for the QNX and pthread calls the demo makes, and RAII owners
// for its kernel objects. Each makes the native call directly so the QNX API
// stays visible.
#pragma once

#include <pthread.h>
#include <sched.h>
#include <semaphore.h>
#include <sys/neutrino.h>
#include <sys/siginfo.h>
#include <time.h>

#include <cerrno>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>

namespace ichnos {

[[noreturn]] inline void die(const char *what, int err) {
    std::fprintf(stderr, "ichnos-demo: %s: %s\n", what, std::strerror(err));
    std::exit(EXIT_FAILURE);
}

inline std::uint64_t now_ns() {
    timespec ts{};
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return static_cast<std::uint64_t>(ts.tv_sec) * 1'000'000'000ull + ts.tv_nsec;
}

// Busy-wait so the thread stays runnable and competes for the CPU.
inline void spin_for_us(std::uint64_t us) {
    const std::uint64_t until = now_ns() + us * 1000;
    while (now_ns() < until) {
    }
}

inline void sleep_us(std::uint64_t us) {
    const timespec ts{static_cast<time_t>(us / 1'000'000), static_cast<long>(us % 1'000'000) * 1000};
    nanosleep(&ts, nullptr);
}

// Restricts the calling thread's runmask to CPU 0.
inline void pin_to_cpu0() {
    if (ThreadCtl(_NTO_TCTL_RUNMASK, reinterpret_cast<void *>(0x1)) == -1) die("ThreadCtl(RUNMASK)", errno);
}

// Switches the calling thread to SCHED_FIFO at `priority`.
inline void set_fifo_priority(int priority) {
    sched_param param{};
    param.sched_priority = priority;
    if (int err = pthread_setschedparam(pthread_self(), SCHED_FIFO, &param)) die("pthread_setschedparam", err);
}

// Starts body(arg) in a new SCHED_FIFO thread at `priority`.
inline pthread_t start_fifo_thread(void *(*body)(void *), int priority, void *arg) {
    pthread_attr_t attr;
    pthread_attr_init(&attr);
    pthread_attr_setinheritsched(&attr, PTHREAD_EXPLICIT_SCHED);
    pthread_attr_setschedpolicy(&attr, SCHED_FIFO);
    sched_param param{};
    param.sched_priority = priority;
    pthread_attr_setschedparam(&attr, &param);
    pthread_t tid;
    if (int err = pthread_create(&tid, &attr, body, arg)) die("pthread_create", err);
    pthread_attr_destroy(&attr);
    return tid;
}

// Private channel plus a side-channel connection to it, for timer pulses.
class Channel {
   public:
    Channel() {
        chid_ = ChannelCreate(_NTO_CHF_PRIVATE);
        if (chid_ == -1) die("ChannelCreate", errno);
        coid_ = ConnectAttach(0, 0, chid_, _NTO_SIDE_CHANNEL, 0);
        if (coid_ == -1) die("ConnectAttach", errno);
    }
    ~Channel() {
        ConnectDetach(coid_);
        ChannelDestroy(chid_);
    }
    Channel(const Channel &)            = delete;
    Channel &operator=(const Channel &) = delete;

    int chid() const { return chid_; }
    int coid() const { return coid_; }

    void wait_pulse() const {
        _pulse pulse{};
        if (MsgReceivePulse(chid_, &pulse, sizeof pulse, nullptr) == -1) die("MsgReceivePulse", errno);
    }

   private:
    int chid_ = -1;
    int coid_ = -1;
};

// Periodic CLOCK_MONOTONIC timer that delivers a pulse at a fixed priority.
// The first expiry is absolute (start_ns + period_ns) so every ideal release
// time is known exactly: start_ns + k * period_ns.
class PeriodicTimer {
   public:
    PeriodicTimer(const Channel &channel, int pulse_priority, std::uint64_t start_ns, std::uint64_t period_ns) {
        sigevent event{};
        SIGEV_PULSE_INIT(&event, channel.coid(), pulse_priority, _PULSE_CODE_MINAVAIL, 0);
        id_ = TimerCreate(CLOCK_MONOTONIC, &event);
        if (id_ == -1) die("TimerCreate", errno);
        const _itimer period{start_ns + period_ns, period_ns};
        if (TimerSettime(id_, TIMER_ABSTIME, &period, nullptr) == -1) die("TimerSettime", errno);
    }
    ~PeriodicTimer() { TimerDestroy(id_); }
    PeriodicTimer(const PeriodicTimer &)            = delete;
    PeriodicTimer &operator=(const PeriodicTimer &) = delete;

   private:
    timer_t id_ = -1;
};

// Mutex with an explicit protocol. QNX defaults to PTHREAD_PRIO_INHERIT, so the
// "bad" mode must ask for PTHREAD_PRIO_NONE on purpose.
class Mutex {
   public:
    explicit Mutex(int protocol) {
        pthread_mutexattr_t attr;
        pthread_mutexattr_init(&attr);
        if (int err = pthread_mutexattr_setprotocol(&attr, protocol)) die("pthread_mutexattr_setprotocol", err);
        if (int err = pthread_mutex_init(&mutex_, &attr)) die("pthread_mutex_init", err);
        pthread_mutexattr_destroy(&attr);
    }
    ~Mutex() { pthread_mutex_destroy(&mutex_); }
    Mutex(const Mutex &)            = delete;
    Mutex &operator=(const Mutex &) = delete;

    void lock() {
        if (int err = pthread_mutex_lock(&mutex_)) die("pthread_mutex_lock", err);
    }
    void unlock() {
        if (int err = pthread_mutex_unlock(&mutex_)) die("pthread_mutex_unlock", err);
    }

   private:
    pthread_mutex_t mutex_;
};

// Binary POSIX semaphore used as a lock. It has no owner, so the kernel has
// no thread to boost while another thread waits in sem_wait.
class Semaphore {
   public:
    Semaphore() {
        if (sem_init(&sem_, 0, 1) == -1) die("sem_init", errno);
    }
    ~Semaphore() { sem_destroy(&sem_); }
    Semaphore(const Semaphore &)            = delete;
    Semaphore &operator=(const Semaphore &) = delete;

    void wait() {
        if (sem_wait(&sem_) == -1) die("sem_wait", errno);
    }
    void post() {
        if (sem_post(&sem_) == -1) die("sem_post", errno);
    }

   private:
    sem_t sem_;
};

}  // namespace ichnos
