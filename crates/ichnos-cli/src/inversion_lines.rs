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

//! The `inversions` listing: mutex inversions, message-passing inversions
//! and semaphore stalls, one line each in time order.

use crate::describe::{owner_chain, thread};
use crate::units::ns;
use ichnos_core::Summary;

/// A trace with only mutex inversions keeps the unprefixed lines the docs quote.
pub fn inversion_lines(s: &Summary) -> Vec<String> {
    let at =
        |start, duration| format!("at {} for {}", ns(s.trace.since_start(start)), ns(duration));
    let hex = |v: Option<u64>| v.map_or("-".into(), |v| format!("{v:#x}"));
    let mut lines: Vec<(u64, &str, String)> = Vec::new();
    lines.extend(s.inversions.iter().map(|i| {
        let line = format!(
            "{}: mutex {:#x}, owner {}, waiter {}, medium {} on cpu {}",
            at(i.start_ns, i.duration_ns),
            i.sync_p,
            owner_chain(i),
            thread(&i.waiter),
            thread(&i.medium),
            i.cpu
        );
        (i.start_ns, "mutex", line)
    }));
    lines.extend(s.ipc_inversions.iter().map(|x| {
        let line = format!(
            "{}: message to chid {} (coid {}), client {} waited on server {}, medium {} on cpu {}",
            at(x.start_ns, x.duration_ns),
            hex(x.chid.map(u64::from)),
            hex(x.coid.map(u64::from)),
            thread(&x.client),
            thread(&x.server),
            thread(&x.medium),
            x.cpu
        );
        (x.start_ns, "ipc", line)
    }));
    lines.extend(s.sem_stalls.iter().map(|x| {
        let holder = x
            .likely_holder
            .as_ref()
            .map_or(String::new(), |h| format!(", likely holder {}", thread(h)));
        let line = format!(
            "{}: semaphore {}, waiter {}, ran {} on cpu {}{holder}",
            at(x.start_ns, x.duration_ns),
            hex(x.sync_p),
            thread(&x.waiter),
            thread(&x.ran),
            x.cpu
        );
        (x.start_ns, "sem", line)
    }));
    let prefix = !(s.ipc_inversions.is_empty() && s.sem_stalls.is_empty());
    lines.sort_by_key(|l| l.0);
    lines
        .into_iter()
        .map(|(_, kind, line)| match prefix {
            true => format!("{kind}: {line}"),
            false => line,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_summary::SummaryBuilder;
    use ichnos_core::{Inversion, SemStall, ThreadPrio};

    #[test]
    fn mixed_kinds_are_prefixed_and_in_time_order() {
        let t = |tid, priority| ThreadPrio {
            pid: 1,
            tid,
            priority,
        };
        let mut s = SummaryBuilder::new().build();
        let mutex = Inversion {
            sync_p: 0x10,
            owner: t(2, 10),
            via: None,
            waiter: t(4, 30),
            medium: t(3, 20),
            start_ns: 2_000,
            duration_ns: 1_000,
            cpu: 1,
            medium_ns: 1,
        };
        s.inversions.push(mutex);
        let only_mutex = inversion_lines(&s);
        assert!(only_mutex[0].starts_with("at "), "{only_mutex:?}");
        s.sem_stalls.push(SemStall {
            sync_p: None,
            waiter: t(4, 30),
            ran: t(3, 20),
            likely_holder: None,
            start_ns: 1_000,
            duration_ns: 500,
            cpu: 0,
        });
        let lines = inversion_lines(&s);
        assert_eq!(lines.len(), 2);
        assert_eq!(
            lines[0],
            format!(
                "sem: at {} for 500 ns: semaphore -, waiter tid 4 prio 30, ran tid 3 prio 20 on cpu 0",
                ns(s.trace.since_start(1_000))
            )
        );
        assert_eq!(lines[1], format!("mutex: {}", only_mutex[0]));
    }
}
