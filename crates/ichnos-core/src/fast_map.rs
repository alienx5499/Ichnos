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

//! A `HashMap` and `HashSet` with a cheap hasher for the per-event maps keyed by small
//! integers (pids, tids, CPUs). The keys come from the trace file, so the
//! worst a crafted trace can do is collide its own keys and slow its own
//! analysis; SipHash's flood resistance buys nothing for a local tool.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

pub(crate) type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<FastHasher>>;
pub(crate) type FastSet<K> = HashSet<K, BuildHasherDefault<FastHasher>>;

/// The multiply-rotate hash of rustc's `FxHasher`, one word at a time.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct FastHasher(u64);

const K: u64 = 0x517c_c1b7_2722_0a95;

impl FastHasher {
    fn add(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(K);
    }
}

impl Hasher for FastHasher {
    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut word = [0u8; 8];
            word[..chunk.len()].copy_from_slice(chunk);
            self.add(u64::from_le_bytes(word));
        }
    }

    fn write_u8(&mut self, i: u8) {
        self.add(u64::from(i));
    }

    fn write_u32(&mut self, i: u32) {
        self.add(u64::from(i));
    }

    fn write_u64(&mut self, i: u64) {
        self.add(i);
    }

    fn write_usize(&mut self, i: usize) {
        self.add(i as u64);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::ThreadKey;

    #[test]
    fn keys_that_differ_hash_apart_and_maps_work() {
        let mut map: FastMap<ThreadKey, u32> = FastMap::default();
        for pid in 0..64 {
            for tid in 0..64 {
                map.insert(ThreadKey { pid, tid }, pid * 64 + tid);
            }
        }
        assert_eq!(map.len(), 64 * 64);
        assert_eq!(map[&ThreadKey { pid: 7, tid: 9 }], 7 * 64 + 9);
        let hash = |k: ThreadKey| {
            let mut h = FastHasher::default();
            std::hash::Hash::hash(&k, &mut h);
            h.finish()
        };
        assert_ne!(
            hash(ThreadKey { pid: 1, tid: 2 }),
            hash(ThreadKey { pid: 2, tid: 1 })
        );
    }
}
