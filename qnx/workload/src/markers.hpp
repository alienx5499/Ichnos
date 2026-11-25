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

enum class marker_e : int {
    RUN_START     = 1,   // string: "ichnos-demo <mode=bad|mode=fixed|lock=sem|lock=ipc> period_us=.."
    RUN_SUMMARY   = 2,   // string: summary line
    LOOP_START    = 10,  // ints: seq, wake latency in us (wake time minus ideal release)
    LOOP_END      = 11,  // ints: seq, response in us (end time minus wake time)
    DEADLINE_MISS = 12,  // ints: seq, response in us
    LOCK_REQUEST  = 20,  // ints: role, seq
    LOCK_ACQUIRED = 21,  // ints: role, seq
    LOCK_RELEASED = 22,  // ints: role, seq
};

enum class role_e : unsigned {
    LOW    = 0,
    MEDIUM = 1,
    HIGH   = 2
};

// A string whose length is a multiple of 4 is logged without its terminator,
// and traceprinter then shows raw words; one trailing space avoids that.
inline void mark(marker_e code, const char *text) {
    char padded[128];
    (void)std::snprintf(padded, sizeof padded, "%s%s", text, std::strlen(text) % 4 == 0 ? " " : "");
    (void)TraceEvent(_NTO_TRACE_INSERTUSRSTREVENT, static_cast<int>(code), padded);
}

inline void mark(marker_e code, unsigned d1, unsigned d2) {
    (void)TraceEvent(_NTO_TRACE_INSERTSUSEREVENT, static_cast<int>(code), d1, d2);
}

inline void mark(marker_e code, role_e role, unsigned seq) {
    mark(code, static_cast<unsigned>(role), seq);
}

}  // namespace ichnos
