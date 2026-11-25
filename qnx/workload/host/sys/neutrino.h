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

// Lint-only stand-in for the QNX <sys/neutrino.h>: declares just what the demo
// calls so clang-tidy can parse it on a host without the QNX SDP. Never linked.
#pragma once

#include <signal.h>
#include <stdint.h>
#include <time.h>

#define EOK                     0
#define _NTO_CHF_PRIVATE        0x0001
#define _NTO_CHF_FIXED_PRIORITY 0x0002
#define _NTO_SIDE_CHANNEL       0x40000000
#define _NTO_TCTL_RUNMASK       4
#define _PULSE_CODE_MINAVAIL    0
#ifndef TIMER_ABSTIME
#define TIMER_ABSTIME 1
#endif
#define SIGEV_PULSE_INIT(e, coid, prio, code, value) \
    ((void)(e), (void)(coid), (void)(prio), (void)(code), (void)(value))

typedef int64_t rcvid_t;

struct _pulse {
    uint16_t type;
    uint16_t subtype;
    int8_t   code;
    uint8_t  zero[3];
    int32_t  value;
    int32_t  scoid;
};

struct _itimer {
    uint64_t nsec;
    uint64_t interval_nsec;
};

int     ChannelCreate(unsigned flags);
int     ChannelDestroy(int chid);
int     ConnectAttach(uint32_t nd, pid_t pid, int chid, unsigned index, int flags);
int     ConnectDetach(int coid);
int     MsgReceivePulse(int chid, void *pulse, size_t bytes, void *info);
rcvid_t MsgReceive(int chid, void *msg, size_t bytes, void *info);
int     MsgReply(rcvid_t rcvid, long status, const void *msg, size_t bytes);
long    MsgSend(int coid, const void *smsg, size_t sbytes, void *rmsg, size_t rbytes);
int     MsgSendPulse(int coid, int priority, int code, int value);
int     ThreadCtl(int cmd, void *data);
int     TimerCreate(clockid_t id, const struct sigevent *event);
int     TimerSettime(int id, int flags, const struct _itimer *nvalue, struct _itimer *ovalue);
int     TimerDestroy(int id);
