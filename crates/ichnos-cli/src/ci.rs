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

//! Gate checks for CI: GitHub workflow annotations and JUnit XML.

use crate::gate::Line;
use ichnos_core::Status;

/// GitHub workflow commands; their properties and data use `%` escapes.
pub fn annotations(checks: &[Line]) -> String {
    let escape = |s: &str, property: bool| {
        let s = s
            .replace('%', "%25")
            .replace('\r', "%0D")
            .replace('\n', "%0A");
        if property {
            s.replace(':', "%3A").replace(',', "%2C")
        } else {
            s
        }
    };
    checks
        .iter()
        .filter(|c| c.failed())
        .map(|c| {
            let title = format!("ichnos gate: {}", c.name);
            format!(
                "::error title={}::{}\n",
                escape(&title, true),
                escape(&c.message, false)
            )
        })
        .collect()
}

pub fn junit(checks: &[Line]) -> String {
    let count = |s: Status| checks.iter().filter(|c| c.status == s).count();
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<testsuites>\n  <testsuite name=\"ichnos gate\" tests=\"{}\" failures=\"{}\" skipped=\"{}\">\n",
        checks.len(),
        count(Status::Fail),
        count(Status::Skip)
    );
    for c in checks {
        let open = format!(
            "    <testcase classname=\"ichnos.gate\" name=\"{}\"",
            xml(c.name)
        );
        out += &match c.status {
            Status::Pass => format!(
                "{open}>\n      <system-out>{}</system-out>\n    </testcase>\n",
                xml(&c.message)
            ),
            Status::Fail => format!(
                "{open}>\n      <failure message=\"{}\"/>\n    </testcase>\n",
                xml(&c.message)
            ),
            Status::Skip => format!(
                "{open}>\n      <skipped message=\"{}\"/>\n    </testcase>\n",
                xml(&c.message)
            ),
        };
    }
    out + "  </testsuite>\n</testsuites>\n"
}

/// Text safe in XML 1.0 content and attributes: specials and line breaks as
/// references, characters XML 1.0 forbids dropped.
fn xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            '\'' => out += "&apos;",
            '\t' | '\n' | '\r' => out += &format!("&#{};", u32::from(c)),
            '\u{0}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => {}
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(status: Status, message: &str) -> Line {
        Line {
            name: "lock_wait_max_ns",
            status,
            message: message.into(),
        }
    }

    #[test]
    fn annotations_escape_and_skip_passes() {
        let checks = [
            check(Status::Pass, "ok"),
            check(Status::Fail, "50% up,\nbad"),
        ];
        assert_eq!(
            annotations(&checks),
            "::error title=ichnos gate%3A lock_wait_max_ns::50%25 up,%0Abad\n"
        );
    }

    #[test]
    fn junit_escapes_messages() {
        let xml = junit(&[check(Status::Fail, "a<b & \"c\"")]);
        assert!(xml.contains("failures=\"1\""));
        assert!(xml.contains("message=\"a&lt;b &amp; &quot;c&quot;\""));
        let xml = junit(&[check(Status::Pass, "x\r\n\u{1b}\u{0}'y'</system-out>")]);
        assert!(
            xml.contains("<system-out>x&#13;&#10;&apos;y&apos;&lt;/system-out&gt;</system-out>")
        );
    }

    #[test]
    fn annotation_text_cannot_start_a_command() {
        let checks = [check(Status::Fail, "x\r\n::error::pwned")];
        let out = annotations(&checks);
        assert_eq!(out.lines().count(), 1);
        assert!(out.ends_with("::x%0D%0A::error::pwned\n"));
    }
}
