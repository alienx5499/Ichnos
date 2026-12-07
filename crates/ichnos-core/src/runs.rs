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

//! The run open on each CPU, cut into slices at every thread state event so
//! each slice can be judged against the state that held during it.

use crate::timeline::{ThreadKey, Transition};
use ichnos_kev::ThreadState;

/// CPUs as bits, CPU 0 lowest.
pub(crate) type CpuSet = u64;

/// `cpu` as a [`CpuSet`]; shortcut: CPUs from 64 up are left out (empty
/// set), widen the set if QNX ever runs on more.
pub(crate) fn cpu_bit(cpu: u8) -> CpuSet {
    1u64.checked_shl(u32::from(cpu)).unwrap_or(0)
}

/// Whether a thread running at `priority` is a medium: strictly above the
/// thread the waiter depends on (`low`) and strictly below the waiter (`high`).
pub(crate) fn is_medium(low: u32, priority: u32, high: u32) -> bool {
    low < priority && priority < high
}

/// The part of a thread's run on one CPU not yet judged.
#[derive(Debug, Clone, Copy)]
struct UnjudgedRun {
    key: ThreadKey,
    priority: Option<u32>,
    start_ns: u64,
}

/// A judged slice of one thread's run on one CPU. Not a lanes `Segment`,
/// which is a stretch of one thread's state drawn in a swimlane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Slice {
    pub(crate) key: ThreadKey,
    pub(crate) priority: u32,
    pub(crate) cpu: u8,
    pub(crate) start_ns: u64,
    pub(crate) end_ns: u64,
}

#[derive(Debug, Default)]
pub(crate) struct OpenRuns {
    open: Vec<Option<UnjudgedRun>>,
    /// Reused per cut.
    slices: Vec<Slice>,
}

impl OpenRuns {
    /// Ends the run of `t`'s thread and opens a new one when it starts
    /// running; call after [`OpenRuns::cut`] at `t.time_ns`.
    pub(crate) fn on_transition(&mut self, t: &Transition) {
        for run in &mut self.open {
            if run.is_some_and(|r| r.key == t.key) {
                *run = None;
            }
        }
        if t.to == ThreadState::Running {
            let cpu = usize::from(t.cpu);
            if self.open.len() <= cpu {
                self.open.resize(cpu + 1, None);
            }
            self.open[cpu] = Some(UnjudgedRun {
                key: t.key,
                priority: t.priority,
                start_ns: t.time_ns,
            });
        }
    }

    /// Cuts every open run at `now_ns` and restarts it there. Returns the
    /// slices with a known priority and positive length, by CPU. Apply and
    /// outcome in one call, on purpose: the slices live in a reused buffer.
    pub(crate) fn cut(&mut self, now_ns: u64) -> &[Slice] {
        self.slices.clear();
        for (cpu, run) in self.open.iter_mut().enumerate() {
            let Some(run) = run.as_mut() else { continue };
            let start_ns = run.start_ns;
            // a timestamp going back must not reopen time already judged
            run.start_ns = start_ns.max(now_ns);
            let Some(priority) = run.priority.filter(|_| now_ns > start_ns) else {
                continue;
            };
            self.slices.push(Slice {
                key: run.key,
                priority,
                cpu: cpu as u8,
                start_ns,
                end_ns: now_ns,
            });
        }
        &self.slices
    }

    /// The priority running on each CPU; `None` for a free CPU or an
    /// unknown priority.
    pub(crate) fn priorities(&self) -> impl Iterator<Item = Option<u32>> + '_ {
        self.open.iter().map(|r| r.and_then(|r| r.priority))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(tid: u32, cpu: u8, time_ns: u64, to: ThreadState, priority: Option<u32>) -> Transition {
        Transition {
            key: ThreadKey { pid: 1, tid },
            cpu,
            time_ns,
            from: None,
            to,
            priority,
        }
    }

    fn slice(tid: u32, priority: u32, cpu: u8, start_ns: u64, end_ns: u64) -> Slice {
        Slice {
            key: ThreadKey { pid: 1, tid },
            priority,
            cpu,
            start_ns,
            end_ns,
        }
    }

    #[test]
    fn cuts_each_run_and_restarts_it() {
        let mut runs = OpenRuns::default();
        runs.on_transition(&t(1, 1, 10, ThreadState::Running, Some(5)));
        runs.on_transition(&t(2, 0, 20, ThreadState::Running, Some(7)));
        assert_eq!(
            runs.cut(30),
            [slice(2, 7, 0, 20, 30), slice(1, 5, 1, 10, 30)]
        );
        assert_eq!(
            runs.cut(35),
            [slice(2, 7, 0, 30, 35), slice(1, 5, 1, 30, 35)]
        );
        assert_eq!(runs.priorities().collect::<Vec<_>>(), [Some(7), Some(5)]);
    }

    #[test]
    fn a_state_event_ends_the_run() {
        let mut runs = OpenRuns::default();
        runs.on_transition(&t(1, 0, 10, ThreadState::Running, Some(5)));
        runs.on_transition(&t(1, 0, 20, ThreadState::Ready, Some(5)));
        assert!(runs.cut(30).is_empty());
        // moving to another CPU leaves the old one free
        runs.on_transition(&t(1, 0, 30, ThreadState::Running, Some(5)));
        runs.on_transition(&t(1, 2, 40, ThreadState::Running, Some(5)));
        assert_eq!(runs.priorities().collect::<Vec<_>>(), [None, None, Some(5)]);
    }

    #[test]
    fn skips_unknown_priority_empty_and_backward_pieces() {
        let mut runs = OpenRuns::default();
        runs.on_transition(&t(1, 0, 10, ThreadState::Running, None));
        runs.on_transition(&t(2, 1, 10, ThreadState::Running, Some(5)));
        assert_eq!(runs.cut(20), [slice(2, 5, 1, 10, 20)]);
        assert!(runs.cut(20).is_empty());
        assert!(runs.cut(15).is_empty());
        // time judged up to 20 is not judged again
        assert_eq!(runs.cut(25), [slice(2, 5, 1, 20, 25)]);
    }

    #[test]
    fn cpu_bit_drops_cpus_from_64() {
        assert_eq!(cpu_bit(0), 1);
        assert_eq!(cpu_bit(63), 1 << 63);
        assert_eq!(cpu_bit(64), 0);
    }
}
