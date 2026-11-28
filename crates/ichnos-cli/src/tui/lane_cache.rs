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

//! The Timeline's lanes per (inversion, zoom), so stepping back is instant.

use anyhow::Result;
use ichnos_core::Lane;
use std::collections::VecDeque;

/// Which timeline the lanes belong to: inversion index and zoom.
pub type Key = (usize, i8);

/// Timelines kept: every zoom level (8) of the current and previous inversion.
pub const CAPACITY: usize = 16;

#[derive(Default)]
pub struct LaneCache {
    entries: VecDeque<(Key, Vec<Lane>)>,
}

impl LaneCache {
    pub fn contains(&self, key: Key) -> bool {
        self.entries.iter().any(|(k, _)| *k == key)
    }

    /// The lanes of `key`, read with `load` when not cached; the least
    /// recently used timeline goes when more than [`CAPACITY`] are kept.
    pub fn get_or_load(
        &mut self,
        key: Key,
        load: impl FnOnce() -> Result<Vec<Lane>>,
    ) -> Result<&[Lane]> {
        let entry = match self.entries.iter().position(|(k, _)| *k == key) {
            Some(i) => self.entries.remove(i).expect("position is in range"),
            None => (key, load()?),
        };
        if self.entries.len() == CAPACITY {
            self.entries.pop_front();
        }
        self.entries.push_back(entry);
        let (_, lanes) = self.entries.back().expect("just pushed");
        Ok(lanes)
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_a_bounded_number_of_timelines_most_recent_first() {
        let mut cache = LaneCache::default();
        let mut loads = 0;
        for inversion in 0..40 {
            cache
                .get_or_load((inversion, 0), || {
                    loads += 1;
                    Ok(Vec::new())
                })
                .unwrap();
        }
        assert!(cache.len() <= CAPACITY, "{} timelines kept", cache.len());
        // the latest are kept; using one again keeps it over older ones
        assert!(cache.contains((39, 0)) && !cache.contains((0, 0)));
        cache
            .get_or_load((39 - CAPACITY + 1, 0), || unreachable!())
            .unwrap();
        cache.get_or_load((100, 1), || Ok(Vec::new())).unwrap();
        assert!(cache.contains((39 - CAPACITY + 1, 0)));
        assert!(!cache.contains((39 - CAPACITY + 2, 0)));
        assert_eq!(loads, 40);
    }
}
