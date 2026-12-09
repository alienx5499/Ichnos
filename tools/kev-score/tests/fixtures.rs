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

//! Scores the committed QNX captures: each must come out on the right side.

use kev_score::{read_score, Group};
use std::path::Path;

fn fixture(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name)
}

#[test]
fn every_committed_capture_is_scored_right() {
    for (file, group, found) in [
        ("inversion-bad.kev", "bad-smp2", 16),
        ("inversion-fixed.kev", "fixed-smp2", 0),
        ("inversion-sem.kev", "sem-smp2", 13),
        ("inversion-ipc-bad.kev", "ipc-bad-smp2", 74),
        ("inversion-ipc-fixed.kev", "ipc-fixed-smp2", 0),
    ] {
        let score = read_score(&fixture(file)).unwrap();
        let group = Group::parse(group).unwrap();
        assert_eq!(score.found(), found, "{file}");
        assert!(score.correct(&group), "{file}");
        assert!(score.max_lock_wait_us.is_some(), "{file}");
    }
}

#[test]
fn a_stock_capture_without_a_run_marker_is_scored_over_all_processes() {
    let score = read_score(&fixture("boot.kev")).unwrap();
    assert_eq!(score.found(), 0);
    assert!(score.correct(&Group::parse("stock-idle-smp2").unwrap()));
    assert_eq!((score.events, score.unresolved_mutex_waits), (44430, 29));
    assert_eq!(score.worst_mutex_wait_us, Some(108));
}
