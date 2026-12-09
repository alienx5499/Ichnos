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
//! Trace text made safe to print: a process name or marker string never
//! moves the cursor, starts a new line or adds Markdown or JSON syntax.

use std::fmt::Write;

/// Control characters (CR, LF, ESC, ...) as `\u{..}` escapes.
pub fn clean(s: &str) -> String {
    if !s.chars().any(char::is_control) {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_control() {
            let _ = write!(out, "{}", c.escape_unicode());
        } else {
            out.push(c);
        }
    }
    out
}

/// Every character Markdown treats as syntax.
const MD_SPECIAL: &str = "\\`*_[]<>#|~!&";

/// `clean`, then a backslash before every [`MD_SPECIAL`] character.
pub(crate) fn md(s: &str) -> String {
    let cleaned = clean(s);
    if !cleaned.chars().any(|c| MD_SPECIAL.contains(c)) {
        return cleaned;
    }
    let mut out = String::with_capacity(cleaned.len());
    for c in cleaned.chars() {
        if MD_SPECIAL.contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// JSON for a terminal: serde_json escapes only C0 controls, so DEL and the
/// C1 range (U+009B is a CSI escape) are escaped here. They occur only inside
/// strings, so the JSON stays valid and decodes to the same text.
pub fn json(s: &str) -> String {
    if !s.chars().any(|c| matches!(c, '\u{7f}'..='\u{9f}')) {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\u{7f}'..='\u{9f}' => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_escapes_c1_controls() {
        let raw = serde_json::to_string("a\u{1b}\u{7f}\u{9b}b").unwrap();
        let out = json(&raw);
        assert_eq!(out, r#""a\u001b\u007f\u009bb""#);
        assert_eq!(
            serde_json::from_str::<String>(&out).unwrap(),
            "a\u{1b}\u{7f}\u{9b}b"
        );
    }
}
