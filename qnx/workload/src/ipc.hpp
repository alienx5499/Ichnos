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

// A message-passing server for --lock ipc. A QNX server thread normally runs
// at the priority of the client whose message it received (priority
// inheritance over MsgSend/MsgReceive). A channel created with
// _NTO_CHF_FIXED_PRIORITY turns that off: the server keeps its own priority,
// so a medium thread can preempt it while a high client is REPLY-blocked.
#pragma once

#include <sys/neutrino.h>

#include <cerrno>
#include <cstdint>

#include "qnx.hpp"

namespace ichnos {

class IpcServer {
   public:
    explicit IpcServer(bool fixed_priority) {
        chid_ = ChannelCreate(fixed_priority ? _NTO_CHF_FIXED_PRIORITY : 0);
        if (chid_ == -1) die("ChannelCreate", errno);
        coid_ = ConnectAttach(0, 0, chid_, _NTO_SIDE_CHANNEL, 0);
        if (coid_ == -1) die("ConnectAttach", errno);
    }
    ~IpcServer() {
        ConnectDetach(coid_);
        ChannelDestroy(chid_);
    }
    IpcServer(const IpcServer &)            = delete;
    IpcServer &operator=(const IpcServer &) = delete;

    // Client side: one request. Blocks (SEND, then REPLY) until the server replies.
    void call() const {
        int request = 0;
        if (MsgSend(coid_, &request, sizeof request, nullptr, 0) == -1) die("MsgSend", errno);
    }

    // Server side: receive, work for work_us, reply. A pulse (see stop) ends it.
    void serve(std::uint64_t work_us) const {
        for (;;) {
            _pulse        message{};
            const rcvid_t rcvid = MsgReceive(chid_, &message, sizeof message, nullptr);
            if (rcvid == -1) die("MsgReceive", errno);
            if (rcvid == 0) return;
            spin_for_us(work_us);
            if (MsgReply(rcvid, EOK, nullptr, 0) == -1) die("MsgReply", errno);
        }
    }

    void stop() const {
        if (MsgSendPulse(coid_, -1, _PULSE_CODE_MINAVAIL, 0) == -1) die("MsgSendPulse", errno);
    }

   private:
    int chid_ = -1;
    int coid_ = -1;
};

}  // namespace ichnos
