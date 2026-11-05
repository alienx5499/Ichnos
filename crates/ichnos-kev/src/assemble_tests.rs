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

fn slot(part: u32, cpu: u32, code: u32, lsb: u32, data: [u32; 2]) -> Slot {
    let header = part << 30 | cpu << 24 | 4 << 10 | code;
    let offset = u64::from(lsb);
    Slot {
        header,
        lsb,
        data,
        offset,
    }
}

fn drain(asm: &mut Assembler) -> Vec<Result<RawEvent>> {
    std::iter::from_fn(|| asm.pop()).collect()
}

#[test]
fn joins_interlaced_combine_and_keeps_first_slot_order() {
    let mut asm = Assembler::default();
    asm.push(slot(1, 0, 0xc0, 10, [1, 2]));
    asm.push(slot(0, 0, 1, 11, [3, 4]));
    assert!(
        asm.pop().is_none(),
        "simple event waits behind the open combine"
    );
    asm.push(slot(3, 0, 0xc0, 10, [5, 6]));
    let events: Vec<_> = drain(&mut asm).into_iter().map(Result::unwrap).collect();
    assert_eq!(events[0].words, [1, 2, 5, 6]);
    assert!(events[0].combine);
    assert_eq!(events[1].words, [3, 4]);
}

#[test]
fn reports_orphans_and_unfinished_combines() {
    let mut asm = Assembler::default();
    asm.push(slot(3, 0, 1, 5, [0, 0]));
    asm.push(slot(1, 0, 1, 6, [0, 0]));
    asm.finish();
    let out = drain(&mut asm);
    assert!(matches!(
        out[0],
        Err(KevError::OrphanContinuation { offset: 5 })
    ));
    assert!(matches!(
        out[1],
        Err(KevError::IncompleteCombine { offset: 6 })
    ));
}

#[test]
fn caps_combine_size() {
    let mut asm = Assembler::default();
    asm.push(slot(1, 0, 1, 7, [0, 0]));
    for _ in 0..MAX_COMBINE_BYTES / 8 {
        asm.push(slot(2, 0, 1, 7, [0, 0]));
    }
    asm.push(slot(3, 0, 1, 7, [0, 0]));
    let out = drain(&mut asm);
    assert!(matches!(out[0], Err(KevError::CombineTooLarge { .. })));
}

#[test]
fn widens_timestamps_from_time_events_and_wraps() {
    let mut asm = Assembler::default();
    let mut time = slot(0, 0, 1, 0xffff_fff0, [2, 0xffff_fff0]);
    time.header = 1 << 10 | 1;
    asm.push(time);
    asm.push(slot(0, 0, 1, 0x10, [0, 0]));
    asm.push(slot(0, 1, 1, 0x20, [0, 0]));
    let cycles: Vec<u64> = drain(&mut asm)
        .into_iter()
        .map(|e| e.unwrap().cycles)
        .collect();
    assert_eq!(cycles, [0x2_ffff_fff0, 0x3_0000_0010, 0x20]);
}
