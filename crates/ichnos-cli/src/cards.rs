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

//! The headline counts the playground shows above the report.

use crate::report::{INVERSIONS, IPC_INVERSIONS, SEM_STALLS};
use ichnos_core::Summary;
use serde::Serialize;

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Card {
    pub key: &'static str,
    pub label: &'static str,
    pub value: String,
    /// The count is a finding, so the page marks it.
    pub bad: bool,
}

fn card(key: &'static str, label: &'static str, value: String, bad: bool) -> Card {
    Card {
        key,
        label,
        value,
        bad,
    }
}

fn count(key: &'static str, label: &'static str, n: usize) -> Card {
    card(key, label, n.to_string(), n > 0)
}

pub fn cards(s: &Summary) -> Vec<Card> {
    let m = &s.markers;
    let boosts = s.boosts.len() + s.ipc_boosts.len();
    let misses = if m.loops > 0 {
        format!("{} of {}", m.deadline_misses, m.loops)
    } else {
        "-".into()
    };
    vec![
        count("inversions", INVERSIONS, s.inversions.len()),
        count("sem", SEM_STALLS, s.sem_stalls.len()),
        count("ipc", IPC_INVERSIONS, s.ipc_inversions.len()),
        card("boosts", "Inheritance boosts", boosts.to_string(), false),
        card("misses", "Deadline misses", misses, m.deadline_misses > 0),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_summary::SummaryBuilder;

    #[test]
    fn empty_trace_has_no_bad_card_and_no_misses_ratio() {
        let c = cards(&SummaryBuilder::new().build());
        assert!(c.iter().all(|c| !c.bad));
        assert_eq!(c[0].label, "Priority inversions");
        assert_eq!(c[4].value, "-");
    }
}
