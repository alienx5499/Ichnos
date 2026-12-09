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

//! Builders for hand-made events. Times are in microseconds; pid 7 is the
//! program, tids follow the workload (2 low, 3 medium, 4 high).
#![allow(dead_code)] // each test file uses a different subset

use ichnos_core::{analyze, Config, Scope, Summary, ThreadKey, ThreadPrio};
use ichnos_kev::{
    Class, Event, EventKind, KernelCall, Sched, ThreadEvent, ThreadState, Timestamp, TraceHeader,
    UserData,
};

pub const PID: u32 = 7;
pub const MUTEX: u64 = 0x52_c71f_6d50;
pub const SEM: u64 = 0x4d_7c7c_ef58;

pub fn at(us: u64, cpu: u8, class: Class, code: u16, kind: EventKind) -> Event {
    let time = Timestamp {
        cycles: us * 1000,
        ns: us * 1000,
    };
    Event {
        cpu,
        time,
        class,
        code,
        injected: false,
        kind,
        offset: 0,
    }
}

pub fn thread(us: u64, cpu: u8, pid: u32, tid: u32, state: ThreadState, priority: u32) -> Event {
    let sched = Some(Sched {
        priority,
        policy: 1,
    });
    let kind = EventKind::Thread(ThreadEvent {
        state,
        pid,
        tid,
        sched,
    });
    at(us, cpu, Class::ProcessThread, 0, kind)
}

/// `SYNC_MUTEX_LOCK` entry as the kernel records it: owner has the waiting bit.
pub fn lock(us: u64, cpu: u8, owner_tid: u32) -> Event {
    lock_on(us, cpu, MUTEX, owner_tid)
}

/// [`lock`] on the mutex at `sync_p`.
pub fn lock_on(us: u64, cpu: u8, sync_p: u64, owner_tid: u32) -> Event {
    let words = vec![
        sync_p as u32,
        (sync_p >> 32) as u32,
        0,
        0xb012_0000 | owner_tid,
    ];
    let call = KernelCall::from_code(0x200 | 80, words).unwrap();
    at(us, cpu, Class::KernelCall, 80, EventKind::KernelCall(call))
}

/// [`lock`] with the whole owner word as recorded.
pub fn lock_word(us: u64, cpu: u8, sync_p: u64, owner: u32) -> Event {
    let words = vec![sync_p as u32, (sync_p >> 32) as u32, 0, owner];
    let call = KernelCall::from_code(0x200 | 80, words).unwrap();
    at(us, cpu, Class::KernelCall, 80, EventKind::KernelCall(call))
}

/// `SYNC_MUTEX_LOCK` exit: the call returned without (or after) blocking.
pub fn lock_exit(us: u64, cpu: u8) -> Event {
    let call = KernelCall::from_code(0x200 | 0x80 | 80, vec![0, 0]).unwrap();
    at(
        us,
        cpu,
        Class::KernelCall,
        0x80 | 80,
        EventKind::KernelCall(call),
    )
}

/// `SYNC_SEM_WAIT` entry on the semaphore at `sync_p`.
pub fn sem_wait(us: u64, cpu: u8, sync_p: u64) -> Event {
    let words = vec![sync_p as u32, (sync_p >> 32) as u32, 0, 0, u32::MAX - 3, 0];
    let call = KernelCall::from_code(0x200 | 85, words).unwrap();
    at(us, cpu, Class::KernelCall, 85, EventKind::KernelCall(call))
}

pub fn user(us: u64, cpu: u8, code: u16, data: UserData) -> Event {
    at(us, cpu, Class::User, code, EventKind::User(data))
}

pub fn header() -> TraceHeader {
    TraceHeader {
        ver_major: None,
        ver_minor: None,
        cycles_per_sec: 1_000_000_000,
        cpu_num: 2,
        syspage_len: 0,
        fields: vec![],
    }
}

pub fn run(events: Vec<Event>, min_inversion_ns: u64) -> Summary {
    let config = Config::new(Scope::Pid(PID), min_inversion_ns);
    analyze(&header(), events, &config).unwrap()
}

pub fn key(tid: u32) -> ThreadKey {
    ThreadKey { pid: PID, tid }
}

pub fn prio(tid: u32, priority: u32) -> ThreadPrio {
    ThreadPrio {
        pid: PID,
        tid,
        priority,
    }
}
