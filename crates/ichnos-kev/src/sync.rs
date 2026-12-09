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

//! Sync-object kernel calls: which mutex or semaphore a thread waits on.
//! Word layouts are the 64-bit (`_NTO_TRACE_KERCALL64`) ones.

use crate::kercall::{KernelCall, Phase};

const SYNC_MUTEX_LOCK: u8 = 80;
const SYNC_MUTEX_UNLOCK: u8 = 81;
const SYNC_SEM_WAIT: u8 = 85;

/// A sync kernel call in any phase. The fields are known only on a 64-bit
/// layout entry; every other record of the call carries `None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncCall {
    /// `SYNC_MUTEX_LOCK`: only a contended lock enters the kernel.
    MutexLock(Option<MutexArgs>),
    MutexUnlock(Option<MutexArgs>),
    /// `SYNC_SEM_WAIT`: the semaphore's `sync_t` address.
    SemWait(Option<u64>),
}

/// A mutex's state as the kernel saw it when the call came in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MutexArgs {
    /// User address of the `sync_t`; identifies the mutex within a process.
    pub sync_p: u64,
    /// `sync_t.__count`: recursion count and flag bits.
    pub count: u32,
    /// `sync_t.__owner` as recorded; see [`MutexArgs::owner_tid`].
    pub owner: u32,
}

impl MutexArgs {
    /// The owner's tid: the low 16 bits of `__owner`, whose top bit marks
    /// waiters. The kernel's special values (`_NTO_SYNC_*`, all near
    /// `u32::MAX`) and 0 are not threads.
    pub fn owner_tid(&self) -> Option<u32> {
        let tid = self.owner & 0xffff;
        (self.owner | 0x8000_0000 < 0xffff_ff00 && tid != 0).then_some(tid)
    }

    /// Bits 16 to 27 of `__owner`: the low 12 bits of the owner's pid.
    pub fn owner_pid_index(&self) -> u32 {
        (self.owner >> 16) & 0xfff
    }
}

impl KernelCall {
    /// A mutex lock, mutex unlock or semaphore wait, with its fields on
    /// entry; `None` for other calls.
    pub fn sync_call(&self) -> Option<SyncCall> {
        let words = match self.args_64 && self.phase == Phase::Enter {
            true => &self.args[..],
            false => &[],
        };
        let sync_p = |lo: u32, hi: u32| u64::from(hi) << 32 | u64::from(lo);
        let mutex = match *words {
            [lo, hi, count, owner, ..] => Some(MutexArgs {
                sync_p: sync_p(lo, hi),
                count,
                owner,
            }),
            _ => None,
        };
        match self.number {
            SYNC_MUTEX_LOCK => Some(SyncCall::MutexLock(mutex)),
            SYNC_MUTEX_UNLOCK => Some(SyncCall::MutexUnlock(mutex)),
            SYNC_SEM_WAIT => Some(SyncCall::SemWait(match *words {
                [lo, hi, ..] => Some(sync_p(lo, hi)),
                _ => None,
            })),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: u16 = 1 << 9;
    const EXIT: u16 = 0x80;

    fn sync(code: u16, args: Vec<u32>) -> Option<SyncCall> {
        KernelCall::from_code(code, args).unwrap().sync_call()
    }

    #[test]
    fn reads_mutex_fields_on_wide_entry_only() {
        let words = vec![0xc71f_6d50, 0x52, 0x0800_0000, 0x3012_0002];
        let args = Some(MutexArgs {
            sync_p: 0x52_c71f_6d50,
            count: 0x0800_0000,
            owner: 0x3012_0002,
        });
        let lock = sync(WIDE | 80, words.clone());
        assert_eq!(lock, Some(SyncCall::MutexLock(args)));
        let unlock = sync(WIDE | 81, words.clone());
        assert_eq!(unlock, Some(SyncCall::MutexUnlock(args)));
        let exit = sync(WIDE | EXIT | 80, words.clone());
        assert_eq!(exit, Some(SyncCall::MutexLock(None)));
        assert_eq!(sync(80, words.clone()), Some(SyncCall::MutexLock(None)));
        let short = sync(WIDE | 81, vec![1, 2]);
        assert_eq!(short, Some(SyncCall::MutexUnlock(None)));
        assert_eq!(sync(WIDE | 84, words), None);
    }

    #[test]
    fn reads_sem_address_on_wide_entry_only() {
        let words = vec![0x7c7c_ef58, 0x4d, 0, 0, 0xffff_fffc, 0];
        let wait = sync(WIDE | 85, words.clone());
        assert_eq!(wait, Some(SyncCall::SemWait(Some(0x4d_7c7c_ef58))));
        let exit = sync(WIDE | EXIT | 85, words);
        assert_eq!(exit, Some(SyncCall::SemWait(None)));
    }

    #[test]
    fn decodes_owner_words_seen_in_fixtures() {
        let tid = |owner| {
            let args = MutexArgs {
                sync_p: 0,
                count: 0,
                owner,
            };
            args.owner_tid()
        };
        assert_eq!(tid(0x3012_0002), Some(2));
        assert_eq!(tid(0xb012_0002), Some(2));
        assert_eq!(tid(0xf00c_000f), Some(15));
        assert_eq!(tid(u32::MAX), None);
        assert_eq!(tid(-5i32 as u32), None);
        assert_eq!(tid(0), None);
        let args = MutexArgs {
            sync_p: 0,
            count: 0,
            owner: 0x2013_0001,
        };
        assert_eq!((args.owner_tid(), args.owner_pid_index()), (Some(1), 0x013));
    }
}
