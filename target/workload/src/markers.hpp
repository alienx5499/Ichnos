// User trace events the host analyser looks for in a tracelogger capture.
// Codes are QNX user event codes (_NTO_TRACE_USERFIRST.._NTO_TRACE_USERLAST).
#pragma once

#include <sys/neutrino.h>
#include <sys/trace.h>

#include <cstdint>

namespace ichnos {

enum class Marker : int {
    RunStart = 1,        // string: "ichnos-demo mode=<bad|fixed> period_us=.. deadline_us=.."
    RunEnd = 2,          // string: summary line
    LoopStart = 10,      // ints: seq, wake latency in us (wake time minus ideal release)
    LoopEnd = 11,        // ints: seq, response in us (end time minus ideal release)
    DeadlineMiss = 12,   // ints: seq, response in us
    LockRequest = 20,    // ints: role, seq
    LockAcquired = 21,   // ints: role, seq
    LockReleased = 22,   // ints: role, seq
};

enum class Role : unsigned { Low = 0, Medium = 1, High = 2 };

inline void mark(Marker code, const char* text) {
    TraceEvent(_NTO_TRACE_INSERTUSRSTREVENT, static_cast<int>(code), text);
}

inline void mark(Marker code, unsigned d1, unsigned d2) {
    TraceEvent(_NTO_TRACE_INSERTSUSEREVENT, static_cast<int>(code), d1, d2);
}

inline void mark(Marker code, Role role, unsigned seq) {
    mark(code, static_cast<unsigned>(role), seq);
}

}  // namespace ichnos
