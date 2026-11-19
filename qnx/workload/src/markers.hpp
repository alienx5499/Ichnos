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

// User trace events the host analyser looks for in a tracelogger capture.
// Codes are QNX user event codes (_NTO_TRACE_USERFIRST.._NTO_TRACE_USERLAST).
#pragma once

#include <sys/neutrino.h>
#include <sys/trace.h>

#include <cstdint>
#include <cstdio>
#include <cstring>

namespace ichnos {

enum class Marker : int {
    RunStart     = 1,   // string: "ichnos-demo <mode=bad|mode=fixed|lock=sem|lock=ipc> period_us=.."
    RunSummary   = 2,   // string: summary line
    LoopStart    = 10,  // ints: seq, wake latency in us (wake time minus ideal release)
    LoopEnd      = 11,  // ints: seq, response in us (end time minus wake time)
    DeadlineMiss = 12,  // ints: seq, response in us
    LockRequest  = 20,  // ints: role, seq
    LockAcquired = 21,  // ints: role, seq
    LockReleased = 22,  // ints: role, seq
};

enum class Role : unsigned {
    Low    = 0,
    Medium = 1,
    High   = 2
};

// A string whose length is a multiple of 4 is logged without its terminator,
// and traceprinter then shows raw words; one trailing space avoids that.
inline void mark(Marker code, const char *text) {
    char padded[128];
    std::snprintf(padded, sizeof padded, "%s%s", text, std::strlen(text) % 4 == 0 ? " " : "");
    TraceEvent(_NTO_TRACE_INSERTUSRSTREVENT, static_cast<int>(code), padded);
}

inline void mark(Marker code, unsigned d1, unsigned d2) {
    TraceEvent(_NTO_TRACE_INSERTSUSEREVENT, static_cast<int>(code), d1, d2);
}

inline void mark(Marker code, Role role, unsigned seq) {
    mark(code, static_cast<unsigned>(role), seq);
}

}  // namespace ichnos
