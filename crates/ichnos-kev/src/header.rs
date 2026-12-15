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

//! The text header (`TRACE_KEY::value` pairs) and the syspage that follows it.

use crate::error::{KevError, Result};
use std::io::{BufRead, Read};

const BEGIN: &[u8] = b"TRACE_HEADER_BEGIN::";
const END: &[u8] = b"TRACE_HEADER_END::";
const KEY_PREFIX: &[u8] = b"TRACE_";
/// Real headers are under 1 KiB; the cap stops a corrupt file from eating memory.
pub const MAX_HEADER_LEN: usize = 64 * 1024;
/// Real syspages are a few KiB.
pub const MAX_SYSPAGE_LEN: u64 = 1024 * 1024;
/// The CPU field in an event header is 6 bits wide.
pub const MAX_CPUS: u8 = 64;

/// Trace-wide facts from the header block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceHeader {
    pub ver_major: Option<u32>,
    pub ver_minor: Option<u32>,
    /// Rate of the clock that event timestamps count.
    pub cycles_per_sec: u64,
    pub cpu_num: u8,
    pub syspage_len: u64,
    /// Every `TRACE_KEY::value` pair in file order, keys without the `TRACE_` prefix.
    pub fields: Vec<(String, String)>,
}

impl TraceHeader {
    /// The raw value of a header field, e.g. `get("NODENAME")`.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    pub fn sysname(&self) -> Option<&str> {
        self.get("SYSNAME")
    }
    pub fn nodename(&self) -> Option<&str> {
        self.get("NODENAME")
    }
    pub fn release(&self) -> Option<&str> {
        self.get("SYS_RELEASE")
    }
    pub fn version(&self) -> Option<&str> {
        self.get("SYS_VERSION")
    }
    pub fn machine(&self) -> Option<&str> {
        self.get("MACHINE")
    }

    /// Converts clock cycles to nanoseconds, saturating at `u64::MAX`.
    pub fn cycles_to_ns(&self, cycles: u64) -> u64 {
        // Whole seconds plus the remainder keeps every step in u64 (no 128-bit division)
        // and gives the same floor as cycles * 1e9 / rate: the remainder is below the rate.
        let rate = self.cycles_per_sec;
        let (secs, rest) = (cycles / rate, cycles % rate);
        let Some(rest_ns) = rest.checked_mul(1_000_000_000) else {
            let ns = u128::from(cycles) * 1_000_000_000 / u128::from(rate);
            return u64::try_from(ns).unwrap_or(u64::MAX);
        };
        secs.checked_mul(1_000_000_000)
            .and_then(|ns| ns.checked_add(rest_ns / rate))
            .unwrap_or(u64::MAX)
    }

    /// Validates parsed fields into a header.
    pub fn from_fields(fields: Vec<(String, String)>) -> Result<Self> {
        let find = |key: &str| fields.iter().find(|(k, _)| k == key).map(|(_, v)| v);
        if find("BIG_ENDIAN").is_some() || find("MIDDLE_ENDIAN").is_some() {
            return Err(KevError::Unsupported("big- or middle-endian trace".into()));
        }
        if find("LITTLE_ENDIAN").map(String::as_str) != Some("TRUE") {
            return Err(KevError::MissingField("LITTLE_ENDIAN"));
        }
        if let Some(enc) = find("ENCODING") {
            if enc != "16 byte events" {
                return Err(KevError::Unsupported(format!("encoding {enc:?}")));
            }
        }
        let number = |key: &'static str| -> Result<u64> {
            let value = find(key).ok_or(KevError::MissingField(key))?;
            value.trim().parse().map_err(|_| KevError::BadField {
                key,
                value: value.clone(),
            })
        };
        let cycles_per_sec = number("CYCLES_PER_SEC")?;
        if cycles_per_sec == 0 {
            return Err(bad("CYCLES_PER_SEC", "0"));
        }
        let cpu_num = number("CPU_NUM")?;
        if cpu_num == 0 || cpu_num > u64::from(MAX_CPUS) {
            return Err(bad("CPU_NUM", &cpu_num.to_string()));
        }
        let syspage_len = number("SYSPAGE_LEN")?;
        if syspage_len > MAX_SYSPAGE_LEN {
            return Err(KevError::SyspageTooLarge {
                len: syspage_len,
                limit: MAX_SYSPAGE_LEN,
            });
        }
        let optional = |key| find(key).and_then(|v| v.trim().parse().ok());
        Ok(Self {
            ver_major: optional("VER_MAJOR"),
            ver_minor: optional("VER_MINOR"),
            cycles_per_sec,
            cpu_num: cpu_num as u8,
            syspage_len,
            fields,
        })
    }
}

fn bad(key: &'static str, value: &str) -> KevError {
    KevError::BadField {
        key,
        value: value.into(),
    }
}

/// Reads the header block and the syspage, leaving `reader` at the first event.
/// Returns the header, the raw syspage, and the byte offset of the first event.
pub fn read_header<R: BufRead>(reader: &mut R) -> Result<(TraceHeader, Vec<u8>, u64)> {
    let text = read_header_text(reader)?;
    let header = TraceHeader::from_fields(parse_fields(&text))?;
    let mut syspage = Vec::new();
    // syspage_len is capped by from_fields, so this cannot allocate unboundedly.
    reader
        .by_ref()
        .take(header.syspage_len)
        .read_to_end(&mut syspage)?;
    if (syspage.len() as u64) < header.syspage_len {
        return Err(KevError::Truncated {
            offset: (text.len() + syspage.len()) as u64,
            what: "syspage",
        });
    }
    let events_offset = text.len() as u64 + header.syspage_len;
    Ok((header, syspage, events_offset))
}

/// Reads up to and including `TRACE_HEADER_END::`, consuming nothing after it.
fn read_header_text<R: BufRead>(reader: &mut R) -> Result<Vec<u8>> {
    let mut text = Vec::new();
    loop {
        let buf = reader.fill_buf()?;
        if buf.is_empty() {
            return Err(if text.starts_with(BEGIN) {
                KevError::Truncated {
                    offset: text.len() as u64,
                    what: "header",
                }
            } else {
                KevError::NotKev
            });
        }
        let old_len = text.len();
        let take = buf.len().min(MAX_HEADER_LEN - old_len);
        text.extend_from_slice(&buf[..take]);
        let prefix = text.len().min(BEGIN.len());
        if text[..prefix] != BEGIN[..prefix] {
            return Err(KevError::NotKev);
        }
        let search_from = old_len.saturating_sub(END.len() - 1);
        if let Some(i) = find(&text[search_from..], END) {
            let end = search_from + i + END.len();
            reader.consume(end - old_len);
            text.truncate(end);
            return Ok(text);
        }
        reader.consume(take);
        if text.len() >= MAX_HEADER_LEN {
            return Err(KevError::HeaderTooLong {
                limit: MAX_HEADER_LEN,
            });
        }
    }
}

/// Splits `TRACE_A::1TRACE_B::2` into pairs. Values are not delimited, so a key
/// is the `TRACE_[A-Z0-9_]*` run that ends right before each `::`.
pub fn parse_fields(text: &[u8]) -> Vec<(String, String)> {
    let mut keys = Vec::new(); // (key_start, colon_pos)
    let mut floor = 0;
    let mut pos = 0;
    while let Some(i) = find(&text[pos..], b"::") {
        let colon = pos + i;
        let run_start = text[floor..colon]
            .iter()
            .rposition(|b| !matches!(b, b'A'..=b'Z' | b'0'..=b'9' | b'_'))
            .map_or(floor, |p| floor + p + 1);
        if let Some(k) = find(&text[run_start..colon], KEY_PREFIX) {
            keys.push((run_start + k, colon));
            floor = colon + 2;
        }
        pos = colon + 2;
    }
    let mut fields = Vec::with_capacity(keys.len());
    for (n, &(start, colon)) in keys.iter().enumerate() {
        let value_end = keys.get(n + 1).map_or(text.len(), |&(next, _)| next);
        let key = String::from_utf8_lossy(&text[start + KEY_PREFIX.len()..colon]);
        if key == "HEADER_BEGIN" || key == "HEADER_END" {
            continue;
        }
        let value = String::from_utf8_lossy(&text[colon + 2..value_end]);
        fields.push((key.into_owned(), value.into_owned()));
    }
    fields
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &[u8] = b"TRACE_HEADER_BEGIN::TRACE_VER_MAJOR::2TRACE_LITTLE_ENDIAN::TRUE\
TRACE_CYCLES_PER_SEC::1000TRACE_CPU_NUM::2TRACE_SYSNAME::QNXTRACE_SYSPAGE_LEN::4\
TRACE_FILE_NAME::/tmp/TRACE_x::y.kevTRACE_HEADER_END::";

    #[test]
    fn splits_undelimited_fields() {
        let fields = parse_fields(GOOD);
        assert_eq!(fields[0], ("VER_MAJOR".into(), "2".into()));
        assert_eq!(fields[4], ("SYSNAME".into(), "QNX".into()));
        assert_eq!(fields[5], ("SYSPAGE_LEN".into(), "4".into()));
        // Lowercase text after TRACE_ is not a key, so the value keeps it.
        assert_eq!(
            fields.last().unwrap(),
            &("FILE_NAME".into(), "/tmp/TRACE_x::y.kev".into())
        );
    }

    #[test]
    fn reads_header_and_syspage_without_overreading() {
        let mut input = GOOD.to_vec();
        input.extend_from_slice(b"SYSPevents");
        let mut cursor = std::io::Cursor::new(input);
        let (header, syspage, offset) = read_header(&mut cursor).unwrap();
        assert_eq!(header.cycles_per_sec, 1000);
        assert_eq!(header.cpu_num, 2);
        assert_eq!(header.sysname(), Some("QNX"));
        assert_eq!(syspage, b"SYSP");
        assert_eq!(offset, GOOD.len() as u64 + 4);
        let mut rest = String::new();
        cursor.read_to_string(&mut rest).unwrap();
        assert_eq!(rest, "events");
    }

    #[test]
    fn converts_cycles_to_ns() {
        let (header, _, _) = read_header(&mut [GOOD, b"SYSP"].concat().as_slice()).unwrap();
        assert_eq!(header.cycles_to_ns(1500), 1_500_000_000);
        assert_eq!(header.cycles_to_ns(u64::MAX), u64::MAX);
        // Same floor as the 128-bit formula, at awkward rates and at both overflow edges.
        let mut header = header;
        for rate in [1, 3, 999_999_937, 2_400_000_000, 19_200_000, u64::MAX] {
            header.cycles_per_sec = rate;
            for c in [
                0,
                1,
                rate - 1,
                rate,
                18_446_744_073,
                18_446_744_073_709_551_000,
                u64::MAX,
            ] {
                let want = u64::try_from(u128::from(c) * 1_000_000_000 / u128::from(rate));
                assert_eq!(
                    header.cycles_to_ns(c),
                    want.unwrap_or(u64::MAX),
                    "{c} at {rate}"
                );
            }
        }
    }
}
