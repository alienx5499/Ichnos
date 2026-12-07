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

//! Class-specific payload decoding. Pure functions over an assembled event.

use crate::assemble::RawEvent;
use crate::event::{
    Class, Control, Event, EventKind, Interrupt, ProcessEvent, Sched, ThreadEvent, Timestamp,
    UserData, CONTROL_BUFFER, CONTROL_BUFFER_END, CONTROL_DROPPED, CONTROL_TIME,
};
use crate::kercall::KernelCall;
use crate::thread::ThreadState;

/// Process/thread class codes from 64 up are process events (`_TRACE_PR_TH_*`).
const FIRST_PROCESS_CODE: u16 = 64;
const INT_DELIVER: u16 = 7;

/// Builds the typed event; `ns` comes from the header's clock rate.
pub fn decode(raw: RawEvent, ns: u64) -> Event {
    let class = Class::from_raw(raw.class);
    Event {
        cpu: raw.cpu,
        time: Timestamp {
            cycles: raw.cycles,
            ns,
        },
        class,
        code: raw.code,
        injected: raw.injected,
        kind: decode_kind(class, raw.code, raw.combine, raw.words),
        offset: raw.offset,
    }
}

fn decode_kind(class: Class, code: u16, combine: bool, mut words: Vec<u32>) -> EventKind {
    // Every event has at least one slot, so two words; padding keeps indexing safe regardless.
    if words.len() < 2 {
        words.resize(2, 0);
    }
    match class {
        Class::Control => EventKind::Control(control(code, words)),
        Class::KernelCall => match KernelCall::from_code(code, words) {
            Ok(call) => EventKind::KernelCall(call),
            Err(words) => EventKind::Other(words),
        },
        Class::Interrupt if code == INT_DELIVER => {
            EventKind::Interrupt(Interrupt::Deliver { intr_id: words[0] })
        }
        Class::Interrupt => EventKind::Interrupt(Interrupt::Unknown(words)),
        Class::ProcessThread if code < FIRST_PROCESS_CODE => {
            EventKind::Thread(thread(code, &words))
        }
        Class::ProcessThread => EventKind::Process(process(code, words)),
        Class::User => EventKind::User(user(combine, words)),
        _ => EventKind::Other(words),
    }
}

fn control(code: u16, words: Vec<u32>) -> Control {
    match code {
        CONTROL_TIME => Control::Time {
            msb: words[0],
            lsb: words[1],
        },
        CONTROL_BUFFER => Control::Buffer {
            sequence: words[0],
            num_events: words[1],
        },
        CONTROL_BUFFER_END => Control::BufferEnd,
        CONTROL_DROPPED => Control::Dropped { count: words[0] },
        _ => Control::Unknown(words),
    }
}

fn thread(code: u16, words: &[u32]) -> ThreadEvent {
    ThreadEvent {
        state: ThreadState::from_code(code),
        pid: words[0],
        tid: words[1],
        sched: match words {
            [_, _, priority, policy, ..] => Some(Sched {
                priority: *priority,
                policy: *policy,
            }),
            _ => None,
        },
    }
}

fn process(code: u16, words: Vec<u32>) -> ProcessEvent {
    let (a, b) = (words[0], words[1]);
    match code {
        0x40 => ProcessEvent::Create { ppid: a, pid: b },
        0x80 => ProcessEvent::Destroy { ppid: a, pid: b },
        0xc0 => ProcessEvent::CreateName {
            ppid: a,
            pid: b,
            name: c_string(&words[2..]),
        },
        0x100 => ProcessEvent::DestroyName {
            ppid: a,
            pid: b,
            name: c_string(&words[2..]),
        },
        0x140 => ProcessEvent::ThreadName {
            pid: a,
            tid: b,
            name: c_string(&words[2..]),
        },
        _ => ProcessEvent::Unknown(words),
    }
}

/// String and binary combine events look alike on disk, so a combine
/// payload that is exactly one NUL-terminated, NUL-padded string is text.
fn user(combine: bool, words: Vec<u32>) -> UserData {
    if !combine {
        return UserData::Pair(words[0], words[1]);
    }
    match padded_text(&le_bytes(&words)) {
        Some(text) => UserData::Text(text.to_owned()),
        None => UserData::Words(words),
    }
}

/// Non-empty printable UTF-8 followed by NUL padding only.
fn padded_text(bytes: &[u8]) -> Option<&str> {
    let nul = bytes.iter().position(|&b| b == 0)?;
    let (text, pad) = bytes.split_at(nul);
    let printable = |b: &u8| *b >= 0x20 || matches!(b, b'\t' | b'\n' | b'\r');
    if nul == 0 || !text.iter().all(printable) || !pad.iter().all(|&b| b == 0) {
        return None;
    }
    std::str::from_utf8(text).ok()
}

/// Bytes up to the first NUL, as text (invalid UTF-8 is replaced).
pub fn c_string(words: &[u32]) -> String {
    let bytes = le_bytes(words);
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

fn le_bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &[u8]) -> Vec<u32> {
        text.chunks(4)
            .map(|c| {
                let mut b = [0u8; 4];
                b[..c.len()].copy_from_slice(c);
                u32::from_le_bytes(b)
            })
            .collect()
    }

    #[test]
    fn wide_thread_event_carries_priority() {
        let event = thread(13, &[7, 2, 21, 2]);
        assert_eq!(event.state, ThreadState::Mutex);
        assert_eq!(event.sched.map(|s| s.priority), Some(21));
        assert_eq!(thread(1, &[7, 2]).sched, None);
    }

    #[test]
    fn process_name_stops_at_nul() {
        let mut w = vec![1, 2];
        w.extend(words(b"bin/sh\0\0garbage\0"));
        assert_eq!(
            process(0xc0, w),
            ProcessEvent::CreateName {
                ppid: 1,
                pid: 2,
                name: "bin/sh".into()
            }
        );
    }

    #[test]
    fn user_events_split_into_pair_text_and_words() {
        assert_eq!(user(false, vec![1, 11]), UserData::Pair(1, 11));
        assert_eq!(
            user(true, words(b"Hello world\0\0\0\0\0")),
            UserData::Text("Hello world".into())
        );
        assert_eq!(
            user(true, vec![1, 2, 3, 4]),
            UserData::Words(vec![1, 2, 3, 4])
        );
        assert_eq!(user(true, vec![0x41, 2]), UserData::Words(vec![0x41, 2]));
    }
}
