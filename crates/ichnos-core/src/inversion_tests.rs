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

use super::*;
use crate::sync::SyncModel;
use ichnos_kev::{Class, Event, EventKind, KernelCall, Sched, ThreadEvent, Timestamp};
use ThreadState::{Mutex, Ready, Running};

const PID: u32 = 7;
const MUTEX: u64 = 0x52_c71f_6d50;

/// The timeline, sync model and finder fed as the analyzer feeds them, on CPU 0.
#[derive(Default)]
struct Feed {
    timeline: Timeline,
    sync: SyncModel,
    finder: InversionFinder,
}

impl Feed {
    fn event(us: u64, kind: EventKind) -> Event {
        let time = Timestamp {
            cycles: us * 1000,
            ns: us * 1000,
        };
        let class = Class::ProcessThread;
        let (cpu, code, injected, offset) = (0, 0, false, 0);
        Event {
            cpu,
            time,
            class,
            code,
            injected,
            kind,
            offset,
        }
    }

    fn thread(&mut self, us: u64, tid: u32, state: ThreadState, priority: u32) {
        let sched = Some(Sched {
            priority,
            policy: 1,
        });
        let kind = EventKind::Thread(ThreadEvent {
            state,
            pid: PID,
            tid,
            sched,
        });
        let t = self.timeline.apply(&Self::event(us, kind)).unwrap();
        let change = self.sync.on_transition(&t);
        self.finder.on_transition(&t, &change, &self.timeline);
    }

    /// `SYNC_MUTEX_LOCK` entry by the thread on CPU 0, naming `owner_tid`.
    fn lock(&mut self, owner_tid: u32) {
        let words = vec![
            MUTEX as u32,
            (MUTEX >> 32) as u32,
            0,
            0xb012_0000 | owner_tid,
        ];
        let call = KernelCall::from_code(0x200 | 80, words).unwrap();
        let caller = self.timeline.running_on(0);
        self.sync.on_kernel_call(0, &call, caller, &self.timeline);
    }
}

/// 4 and then 5 block on the mutex 2 holds; it passes to 5, then to 4,
/// twice over: every index forgets an episode once it ends.
#[test]
fn ended_episodes_leave_no_index_entry() {
    let mut f = Feed::default();
    for round in 0..2 {
        let t0 = round * 100;
        f.thread(t0, 2, Running, 10);
        f.thread(t0 + 10, 2, Ready, 10);
        f.thread(t0 + 10, 4, Running, 30);
        f.lock(2);
        f.thread(t0 + 12, 4, Mutex, 30);
        f.thread(t0 + 12, 5, Running, 25);
        f.lock(2);
        f.thread(t0 + 14, 5, Mutex, 25);
        f.thread(t0 + 14, 2, Running, 10);
        // 2 unlocks: the mutex passes to 5, and 4's episode follows it
        f.thread(t0 + 20, 5, Ready, 25);
        assert_eq!(
            f.finder.by_mutex[&(PID, MUTEX)],
            [ThreadKey { pid: PID, tid: 4 }]
        );
        assert!(f
            .finder
            .by_owner
            .contains_key(&ThreadKey { pid: PID, tid: 5 }));
        f.thread(t0 + 20, 2, Ready, 10);
        f.thread(t0 + 21, 5, Running, 25);
        // 5 unlocks: the mutex passes to 4
        f.thread(t0 + 30, 4, Ready, 30);
        f.thread(t0 + 30, 5, Ready, 25);
        f.thread(t0 + 31, 4, Running, 30);
        f.thread(t0 + 40, 4, Ready, 30);
    }
    assert!(f.finder.episodes.is_empty());
    assert!(f.finder.by_owner.is_empty(), "{:?}", f.finder.by_owner);
    assert!(f.finder.by_mutex.is_empty(), "{:?}", f.finder.by_mutex);
}
