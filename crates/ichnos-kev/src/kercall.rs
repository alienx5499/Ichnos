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

//! Kernel call entry/exit events. The code packs the call number (`__KER_*`),
//! the phase, and a flag for 64-bit argument layouts.

const PHASE_SHIFT: u16 = 7;
const NUMBER_MASK: u16 = 0x7f;
/// `_NTO_TRACE_KERCALL64`.
const WIDE_ARGS_64: u16 = 1 << 9;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Phase {
    Enter,
    Exit,
    /// The call was interrupted or its arguments were invalid (`INT_CALL`).
    Interrupted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KernelCall {
    pub phase: Phase,
    /// The `__KER_*` number from `<sys/kercalls.h>`.
    pub number: u8,
    /// Arguments use the 64-bit layout (pointers take two words).
    pub args_64: bool,
    /// Argument words as recorded; layout per call is in the SAT
    /// "Kernel call arguments and return values" table.
    pub args: Vec<u32>,
}

impl KernelCall {
    /// Splits an event code; hands `args` back for the unused phase value.
    pub fn from_code(code: u16, args: Vec<u32>) -> Result<Self, Vec<u32>> {
        let phase = match code >> PHASE_SHIFT & 0x3 {
            0 => Phase::Enter,
            1 => Phase::Exit,
            2 => Phase::Interrupted,
            _ => return Err(args),
        };
        Ok(Self {
            phase,
            number: (code & NUMBER_MASK) as u8,
            args_64: code & WIDE_ARGS_64 != 0,
            args,
        })
    }

    /// The call's name without the `__KER_` prefix, e.g. `SYNC_MUTEX_LOCK`.
    pub fn name(&self) -> Option<&'static str> {
        NAMES
            .get(usize::from(self.number))
            .copied()
            .filter(|n| !n.is_empty())
    }

    /// The return value on exit (the first argument word).
    pub fn ret(&self) -> Option<i32> {
        (self.phase == Phase::Exit)
            .then(|| self.args.first().map(|&w| w as i32))
            .flatten()
    }

    /// The errno on a failed exit: the kernel stores it after a -1 return.
    pub fn errno(&self) -> Option<u32> {
        (self.ret() == Some(-1))
            .then(|| self.args.get(1).copied())
            .flatten()
    }

    /// The `sync_t` fields on entry to `SYNC_MUTEX_LOCK` or `SYNC_MUTEX_UNLOCK`.
    pub fn mutex_args(&self) -> Option<MutexArgs> {
        let is_mutex = matches!(self.number, SYNC_MUTEX_LOCK | SYNC_MUTEX_UNLOCK);
        match self.args[..] {
            [lo, hi, count, owner, ..]
                if is_mutex && self.args_64 && self.phase == Phase::Enter =>
            {
                Some(MutexArgs {
                    sync_p: u64::from(hi) << 32 | u64::from(lo),
                    count,
                    owner,
                })
            }
            _ => None,
        }
    }

    /// The semaphore's `sync_t` address on entry to `SYNC_SEM_WAIT`.
    pub fn sem_wait_sync_p(&self) -> Option<u64> {
        let is_wait = self.number == SYNC_SEM_WAIT && self.args_64 && self.phase == Phase::Enter;
        match self.args[..] {
            [lo, hi, ..] if is_wait => Some(u64::from(hi) << 32 | u64::from(lo)),
            _ => None,
        }
    }
}

const SYNC_MUTEX_LOCK: u8 = 80;
const SYNC_MUTEX_UNLOCK: u8 = 81;
const SYNC_SEM_WAIT: u8 = 85;

/// A mutex's state as the kernel saw it when the call came in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MutexArgs {
    /// User address of the `sync_t`; identifies the mutex within a process.
    pub sync_p: u64,
    /// `sync_t.__count`: recursion count and flag bits.
    pub count: u32,
    /// `sync_t.__owner` as recorded. For a held mutex the low 16 bits are the
    /// owner's tid and the top bit marks waiters; `u32::MAX` is not a thread.
    pub owner: u32,
}

/// Indexed by `__KER_*` number; empty strings are unassigned numbers.
const NAMES: [&str; 108] = [
    "NOP",
    "TRACE_EVENT",
    "RING0",
    "CACHE_CONTROL",
    "SYS_SRANDOM",
    "MSG_REGISTER_EVENT",
    "MSG_SEND_PULSEPTR",
    "SYS_CPUPAGE_GET",
    "SYS_CPUPAGE_SET",
    "MSG_PAUSE",
    "MSG_CURRENT",
    "MSG_SENDV",
    "MSG_SENDVNC",
    "MSG_ERROR",
    "MSG_RECEIVEV",
    "MSG_REPLYV",
    "MSG_READV",
    "MSG_WRITEV",
    "",
    "MSG_INFO",
    "MSG_SEND_PULSE",
    "MSG_DELIVER_EVENT",
    "",
    "",
    "MSG_RECEIVEPULSEV",
    "MSG_VERIFY_EVENT",
    "SIGNAL_KILL",
    "SIGNAL_RETURN",
    "",
    "SIGNAL_ACTION",
    "SIGNAL_PROCMASK",
    "SIGNAL_SUSPEND",
    "SIGNAL_WAITINFO",
    "SIGNAL_KILL_SIGVAL",
    "",
    "CHANNEL_CREATE",
    "CHANNEL_DESTROY",
    "CHANNEL_CTL",
    "",
    "CONNECT_ATTACH",
    "CONNECT_DETACH",
    "CONNECT_SERVER_INFO",
    "CONNECT_CLIENT_INFO",
    "CONNECT_FLAGS",
    "CONNECT_DUPFD",
    "",
    "THREAD_CREATE",
    "THREAD_DESTROY",
    "",
    "THREAD_DETACH",
    "THREAD_JOIN",
    "THREAD_CANCEL",
    "THREAD_CTL",
    "THREAD_CTLEXT",
    "",
    "INTERRUPT_ATTACH",
    "INTERRUPT_QUERY",
    "INTERRUPT_DETACH",
    "INTERRUPT_WAIT",
    "INTERRUPT_MASK",
    "INTERRUPT_UNMASK",
    "INTERRUPT_UNBLOCK",
    "INTERRUPT_CTL",
    "",
    "",
    "CLOCK_TIME",
    "CLOCK_ADJUST",
    "CLOCK_PERIOD",
    "CLOCK_ID",
    "",
    "TIMER_CREATE",
    "TIMER_DESTROY",
    "TIMER_SETTIME",
    "TIMER_INFO",
    "TIMER_ALARM",
    "TIMER_TIMEOUT",
    "TIMER_DELEGATE",
    "SYNC_RWLOCK",
    "SYNC_CREATE",
    "SYNC_DESTROY",
    "SYNC_MUTEX_LOCK",
    "SYNC_MUTEX_UNLOCK",
    "SYNC_CONDVAR_WAIT",
    "SYNC_CONDVAR_SIGNAL",
    "SYNC_SEM_POST",
    "SYNC_SEM_WAIT",
    "SYNC_CTL",
    "SYNC_BARRIER_WAIT",
    "SCHED_GET",
    "SCHED_SET",
    "SCHED_YIELD",
    "SCHED_INFO",
    "SCHED_CTL",
    "MSG_QUEUE_OPEN",
    "MSG_QUEUE_SEND",
    "MSG_QUEUE_RECEIVE",
    "MSG_QUEUE_CLOSE",
    "MSG_QUEUE_CTL",
    "PIPE_OPEN",
    "PIPE_CTL",
    "PIPE_CLOSE",
    "",
    "",
    "",
    "SYNC_TYPE_DESTROY",
    "TEST",
    "SYS_CUSTOM",
    "BAD",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_code_into_phase_number_and_width() {
        let call = KernelCall::from_code(0x28b, vec![0, 0]).unwrap();
        assert_eq!(call.phase, Phase::Exit);
        assert_eq!(call.number, 11);
        assert!(call.args_64);
        assert_eq!(call.name(), Some("MSG_SENDV"));
        assert_eq!(KernelCall::from_code(0x180, vec![5]), Err(vec![5]));
    }

    #[test]
    fn reads_return_value_and_errno() {
        let failed = KernelCall::from_code(0x80 | 73, vec![u32::MAX, 22]).unwrap();
        assert_eq!(failed.ret(), Some(-1));
        assert_eq!(failed.errno(), Some(22));
        let enter = KernelCall::from_code(73, vec![u32::MAX, 22]).unwrap();
        assert_eq!(enter.ret(), None);
        assert_eq!(KernelCall::from_code(18, vec![]).unwrap().name(), None);
    }

    #[test]
    fn reads_mutex_fields_on_lock_entry_only() {
        let words = vec![0xc71f_6d50, 0x52, 0x0800_0000, 0x3012_0002];
        let lock = KernelCall::from_code(WIDE_ARGS_64 | 80, words.clone()).unwrap();
        let args = lock.mutex_args().unwrap();
        assert_eq!(args.sync_p, 0x52_c71f_6d50);
        assert_eq!((args.count, args.owner & 0xffff), (0x0800_0000, 2));
        let exit = KernelCall::from_code(WIDE_ARGS_64 | 0x80 | 80, words.clone()).unwrap();
        assert_eq!(exit.mutex_args(), None);
        let sem = KernelCall::from_code(WIDE_ARGS_64 | 84, words).unwrap();
        assert_eq!(sem.mutex_args(), None);
        let short = KernelCall::from_code(WIDE_ARGS_64 | 81, vec![1, 2]).unwrap();
        assert_eq!(short.mutex_args(), None);
    }

    #[test]
    fn reads_sem_address_on_wait_entry_only() {
        let words = vec![0x7c7c_ef58, 0x4d, 0, 0, 0xffff_fffc, 0];
        let wait = KernelCall::from_code(WIDE_ARGS_64 | 85, words.clone()).unwrap();
        assert_eq!(wait.sem_wait_sync_p(), Some(0x4d_7c7c_ef58));
        let exit = KernelCall::from_code(WIDE_ARGS_64 | 0x80 | 85, words.clone()).unwrap();
        assert_eq!(exit.sem_wait_sync_p(), None);
        let lock = KernelCall::from_code(WIDE_ARGS_64 | 80, words).unwrap();
        assert_eq!(lock.sem_wait_sync_p(), None);
    }
}
