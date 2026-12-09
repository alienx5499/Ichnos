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

//! The causes of mutex waits no capture mode would let ichnos judge, in words.

use ichnos_core::UnjudgedWaits;

/// The waits no capture mode would let ichnos judge, by cause.
pub(crate) fn known_causes(k: &UnjudgedWaits) -> String {
    let causes = [
        (
            k.owner_releasing,
            "owner releasing the mutex as the lock call read it",
        ),
        (
            k.kernel_moved,
            "moved onto the mutex by the kernel with no lock call",
        ),
        (k.open_at_start, "begun before the trace"),
        (k.owner_unseen, "owner not seen in the trace"),
        (k.no_lock_call, "no lock call logged for a running waiter"),
    ];
    let named: Vec<String> = causes
        .iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, why)| format!("{n} {why}"))
        .collect();
    let total = k.total();
    format!(
        "{total} could not be judged for a known reason: {}",
        named.join(", ")
    )
}
