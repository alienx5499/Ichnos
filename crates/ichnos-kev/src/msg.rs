// Copyright (c) 2026, Prabal Patra. All rights reserved.
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! Message-passing kernel calls: the fields that say who sends to whom.
//! Word layouts are the 64-bit (`_NTO_TRACE_KERCALL64`) ones, as the SDP
//! host `traceprinter` labels them.

use crate::kercall::{KernelCall, Phase};

const MSG_SENDV: u8 = 11;
const MSG_SENDVNC: u8 = 12;
const MSG_RECEIVEV: u8 = 14;

/// A message-passing kernel call, decoded as far as the trace allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MsgCall {
    /// `MSG_SENDV` or `MSG_SENDVNC` entry: the caller sends on connection `coid`.
    Send { coid: u32 },
    /// `MSG_RECEIVEV` entry: the caller waits on channel `chid`.
    Receive { chid: u32 },
    /// `MSG_RECEIVEV` exit with a message (not a pulse): the caller now
    /// holds the message of thread `pid`/`tid`, sent at `priority` on the
    /// client's connection `coid` to channel `chid`. A server that passes no
    /// info buffer leaves these zero; that exit decodes to `None`.
    Received {
        rcvid: u32,
        pid: u32,
        tid: u32,
        chid: u32,
        coid: u32,
        priority: u32,
    },
}

impl KernelCall {
    /// The message-passing fields of a send entry, receive entry or
    /// receive exit; `None` for other calls and other layouts.
    pub fn msg_call(&self) -> Option<MsgCall> {
        if !self.args_64 {
            return None;
        }
        match (self.number, self.phase, &self.args[..]) {
            (MSG_SENDV | MSG_SENDVNC, Phase::Enter, [coid, ..]) => {
                Some(MsgCall::Send { coid: *coid })
            }
            (MSG_RECEIVEV, Phase::Enter, [chid, ..]) => Some(MsgCall::Receive { chid: *chid }),
            // rcvid, rmsg[0..3], nd, srcnd, pid, tid, chid, scoid, coid,
            // msglen, srcmsglen, dstmsglen (two words each), priority, ...
            (
                MSG_RECEIVEV,
                Phase::Exit,
                [rcvid, _, _, _, _, _, pid, tid, chid, _, coid, rest @ ..],
            ) if (*rcvid as i32) > 0 && *pid != 0 => Some(MsgCall::Received {
                rcvid: *rcvid,
                pid: *pid,
                tid: *tid,
                chid: *chid,
                coid: *coid,
                priority: *rest.get(6)?,
            }),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: u16 = 1 << 9;
    const EXIT: u16 = 0x80;

    fn call(code: u16, args: Vec<u32>) -> KernelCall {
        KernelCall::from_code(code, args).unwrap()
    }

    // Words from fixtures/inversion-bad.kev; traceprinter shows the same
    // values (inversion-bad.traceprinter.txt, t:0x2ef01186, t:0x2ef085fb,
    // t:0x2f152190).
    #[test]
    fn decodes_calls_as_traceprinter_labels_them() {
        let send = call(WIDE | 11, vec![0xf, 2, 0, 2, 0, 0x58_0105, 3, 0xd000_1065]);
        assert_eq!(send.msg_call(), Some(MsgCall::Send { coid: 0xf }));
        let receive = call(WIDE | 14, vec![2, 1, 0, 0]);
        assert_eq!(receive.msg_call(), Some(MsgCall::Receive { chid: 2 }));
        let words = vec![
            0x1f_000c,
            0x2_0100,
            0,
            0x30_0614,
            0,
            0,
            126_988,
            32,
            1,
            65_548,
            0x4000_0000,
            60,
            0,
            60,
            0,
            1556,
            0,
            21,
            4096,
            0,
        ];
        let received = call(WIDE | EXIT | 14, words.clone());
        let want = MsgCall::Received {
            rcvid: 0x1f_000c,
            pid: 126_988,
            tid: 32,
            chid: 1,
            coid: 0x4000_0000,
            priority: 21,
        };
        assert_eq!(received.msg_call(), Some(want));
        // a pulse (rcvid 0), no info buffer (fixtures/inversion-ipc-bad.kev),
        // a failure, a short record, or another call: nothing
        let mut pulse = words.clone();
        pulse[0] = 0;
        assert_eq!(call(WIDE | EXIT | 14, pulse).msg_call(), None);
        let mut no_info = vec![0; 20];
        no_info[0] = 196_609;
        assert_eq!(call(WIDE | EXIT | 14, no_info).msg_call(), None);
        assert_eq!(call(WIDE | EXIT | 14, vec![u32::MAX, 4]).msg_call(), None);
        assert_eq!(
            call(WIDE | EXIT | 14, words[..12].to_vec()).msg_call(),
            None
        );
        assert_eq!(call(WIDE | 15, vec![0xa, 1, 0]).msg_call(), None);
        assert_eq!(call(11, vec![0xf, 2]).msg_call(), None);
    }
}
