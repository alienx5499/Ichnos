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

//! Parsing and printing of durations, percentages and addresses, and
//! nanoseconds converted to other units.

/// `100us`, `2ms`, `1.5s`, `250ns`; a bare number is nanoseconds.
pub fn parse_duration(text: &str) -> Result<u64, String> {
    let text = text.trim();
    let split = text
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let scale = match unit.trim() {
        "" | "ns" => 1.0,
        "us" | "µs" => 1e3,
        "ms" => 1e6,
        "s" => 1e9,
        other => return Err(format!("unknown unit {other:?}; use ns, us, ms or s")),
    };
    let value: f64 = number
        .parse()
        .map_err(|_| format!("{text:?} is not a duration like 100us"))?;
    Ok((value * scale).round() as u64)
}

/// `20%` or `20` both mean 0.20.
pub fn parse_percent(text: &str) -> Result<f64, String> {
    let number = text.trim().trim_end_matches('%');
    match number.parse::<f64>() {
        Ok(v) if v.is_finite() && v >= 0.0 => Ok(v / 100.0),
        _ => Err(format!("{text:?} is not a percentage like 20%")),
    }
}

/// Nanoseconds in the largest unit that keeps the value at 1 or more.
pub fn ns(value: u64) -> String {
    let v = value as f64;
    match value {
        0..=999 => format!("{value} ns"),
        1_000..=999_999 => format!("{:.1} us", v / 1e3),
        1_000_000..=999_999_999 => format!("{:.2} ms", v / 1e6),
        _ => format!("{:.3} s", v / 1e9),
    }
}

/// An address or id as `0x1f`.
pub fn hex(v: impl std::fmt::LowerHex) -> String {
    format!("{v:#x}")
}

/// `hex`, or `missing` when the trace does not say.
pub fn hex_or(v: Option<impl std::fmt::LowerHex>, missing: &str) -> String {
    v.map_or(missing.into(), hex)
}

/// `hex`, or `-` in a table cell or listing when the trace does not say.
pub fn hex_or_dash(v: Option<impl std::fmt::LowerHex>) -> String {
    hex_or(v, "-")
}

/// Nanoseconds as fractional milliseconds.
pub fn ns_as_ms(ns: u64) -> f64 {
    ns as f64 / 1e6
}

/// Trace nanoseconds as the microseconds a Chrome trace counts in.
pub fn ns_as_us(ns: u64) -> f64 {
    ns as f64 / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations() {
        assert_eq!(parse_duration("100us"), Ok(100_000));
        assert_eq!(parse_duration("2ms"), Ok(2_000_000));
        assert_eq!(parse_duration("1.5s"), Ok(1_500_000_000));
        assert_eq!(parse_duration("250"), Ok(250));
        assert!(parse_duration("5 min").is_err());
        assert!(parse_duration("ms").is_err());
    }

    #[test]
    fn percents() {
        assert_eq!(parse_percent("20%"), Ok(0.2));
        assert_eq!(parse_percent("5"), Ok(0.05));
        assert!(parse_percent("-1%").is_err());
        assert!(parse_percent("lots").is_err());
    }

    #[test]
    fn printing() {
        assert_eq!(ns(850), "850 ns");
        assert_eq!(ns(12_340), "12.3 us");
        assert_eq!(ns(25_057_000), "25.06 ms");
        assert_eq!(ns(3_210_000_000), "3.210 s");
        assert_eq!(hex_or_dash(Some(0x1fu32)), "0x1f");
        assert_eq!(hex_or_dash(None::<u64>), "-");
    }
}
