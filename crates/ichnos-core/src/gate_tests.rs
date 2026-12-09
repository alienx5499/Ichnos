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
use crate::inversion::ThreadPrio;

const SPREAD: Spread = Spread {
    median: 100,
    max: 150,
};

fn with_median(median: u64) -> Option<Spread> {
    Some(Spread { median, max: 999 })
}

#[test]
fn median_at_the_limit_passes_above_fails() {
    let (status, detail) = compare(Some(&SPREAD), with_median(120), Unit::Nanos, 0.2);
    assert_eq!(status, Status::Pass);
    assert_eq!(
        detail,
        Detail::Compared {
            unit: Unit::Nanos,
            candidate: with_median(120).unwrap(),
            baseline_median: 100,
            limit: 120,
        }
    );
    let (status, _) = compare(Some(&SPREAD), with_median(121), Unit::Nanos, 0.2);
    assert_eq!(status, Status::Fail);
    let (status, _) = compare(Some(&SPREAD), with_median(101), Unit::Count, 0.0);
    assert_eq!(status, Status::Fail);
}

#[test]
fn missing_metrics_are_skipped() {
    let skip = |b, c| compare(b, c, Unit::Count, 0.2);
    assert_eq!(skip(None, None), (Status::Skip, Detail::NotInBaseline));
    assert_eq!(
        skip(None, with_median(1)),
        (Status::Skip, Detail::NotInBaseline)
    );
    assert_eq!(
        skip(Some(&SPREAD), None),
        (Status::Skip, Detail::NotInCandidate)
    );
}

#[test]
fn worst_inversion_fails_the_gate() {
    let prio = |tid, priority| ThreadPrio {
        pid: 1,
        tid,
        priority,
    };
    let inv = |duration_ns| Inversion {
        sync_p: 0x10,
        owner: prio(2, 10),
        chain_end: None,
        waiter: prio(3, 20),
        medium: prio(4, 15),
        start_ns: 0,
        duration_ns,
        cpu: 0,
        medium_ns: duration_ns,
    };
    let clean = no_inversions(&[&[], &[]]);
    assert_eq!(clean.status, Status::Pass);
    assert_eq!(
        clean.detail,
        Detail::Inversions {
            runs: 2,
            runs_with: 0,
            worst: None
        }
    );
    let c = no_inversions(&[&[inv(5), inv(9)], &[], &[inv(7)]]);
    assert!(c.failed());
    assert_eq!(
        c.detail,
        Detail::Inversions {
            runs: 3,
            runs_with: 2,
            worst: Some(inv(9))
        }
    );
}

#[test]
fn unjudged_waits_fail_the_gate() {
    let known = UnjudgedWaits {
        kernel_moved: 4,
        ..UnjudgedWaits::default()
    };
    // waits no capture mode would resolve are reported, not failed
    assert_eq!(waits_resolved(&[0, 0], known).status, Status::Pass);
    let c = waits_resolved(&[0, 2, 1], UnjudgedWaits::default());
    assert!(c.failed());
    assert_eq!(
        c.detail,
        Detail::Waits {
            runs: 3,
            runs_with: 2,
            unresolved: 3,
            known: UnjudgedWaits::default(),
        }
    );
}

#[test]
fn worst_sem_stall_fails_the_gate() {
    let prio = |tid, priority| ThreadPrio {
        pid: 1,
        tid,
        priority,
    };
    let stall = |duration_ns| SemStall {
        sync_p: None,
        waiter: prio(4, 30),
        medium: prio(3, 20),
        likely_holder: Some(prio(2, 10)),
        start_ns: 0,
        duration_ns,
        cpu: 0,
    };
    assert_eq!(no_sem_stalls(&[&[], &[]]).status, Status::Pass);
    let c = no_sem_stalls(&[&[stall(5)], &[], &[stall(9), stall(7)]]);
    assert!(c.failed());
    assert_eq!(
        c.detail,
        Detail::SemStalls {
            runs: 3,
            runs_with: 2,
            worst: Some(stall(9))
        }
    );
}

#[test]
fn worst_ipc_inversion_fails_the_gate() {
    let prio = |tid, priority| ThreadPrio {
        pid: 1,
        tid,
        priority,
    };
    let found = |duration_ns| IpcInversion {
        client: prio(4, 30),
        server: prio(2, 10),
        medium: prio(3, 20),
        chid: Some(1),
        coid: None,
        start_ns: 0,
        duration_ns,
        cpu: 0,
        medium_ns: duration_ns,
    };
    assert_eq!(no_ipc_inversions(&[&[], &[]]).status, Status::Pass);
    let c = no_ipc_inversions(&[&[found(5)], &[found(9), found(7)], &[]]);
    assert!(c.failed());
    assert_eq!(
        c.detail,
        Detail::IpcInversions {
            runs: 3,
            runs_with: 2,
            worst: Some(found(9))
        }
    );
}

#[test]
fn verdict_fails_on_any_failed_check() {
    let v = Verdict::of([Status::Pass, Status::Skip, Status::Fail]);
    assert_eq!((v.failed, v.total, v.passed()), (1, 3, false));
    assert!(Verdict::of([Status::Pass, Status::Skip]).passed());
    assert!(Verdict::of([]).passed());
}

#[test]
fn worst_counts_runs_with_findings_and_breaks_ties_to_the_later() {
    let runs: [&[(u64, u8)]; 3] = [&[(5, 0), (2, 1)], &[], &[(5, 2)]];
    assert_eq!(worst(&runs, |f| f.0), (2, Some((5, 2))));
    assert_eq!(worst::<(u64, u8)>(&[&[], &[]], |f| f.0), (0, None));
}
