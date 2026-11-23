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

//! A report as headings, lines and tables, printed as plain text or Markdown.
//! Cells can hold text from the trace (process names, marker strings), so
//! both renderers escape it: one record never spans or forges extra lines.

/// Serialised as `{"kind": "table", "value": {...}}` for the browser page,
/// which inserts cells as text, never as markup.
#[derive(serde::Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "lowercase")]
pub enum Block {
    Title(String),
    Heading(String),
    Line(String),
    Table {
        header: Vec<&'static str>,
        rows: Vec<Vec<String>>,
    },
}

/// Control characters (CR, LF, ESC, ...) as `\u{..}` escapes.
pub fn clean(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_control() {
                c.escape_unicode().to_string()
            } else {
                c.to_string()
            }
        })
        .collect()
}

/// `clean`, then a backslash before every character Markdown treats as syntax.
fn md(s: &str) -> String {
    clean(s)
        .chars()
        .flat_map(|c| {
            let syntax = "\\`*_[]<>#|~!&".contains(c);
            syntax.then_some('\\').into_iter().chain([c])
        })
        .collect()
}

/// JSON for a terminal: serde_json escapes only C0 controls, so DEL and the
/// C1 range (U+009B is a CSI escape) are escaped here. They occur only inside
/// strings, so the JSON stays valid and decodes to the same text.
pub fn json(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\u{7f}'..='\u{9f}' => format!("\\u{:04x}", u32::from(c)),
            _ => c.to_string(),
        })
        .collect()
}

pub fn text(blocks: &[Block]) -> String {
    let mut out = String::new();
    for block in blocks {
        match block {
            Block::Title(t) => out += &format!("{}\n", clean(t)),
            Block::Heading(h) => out += &format!("\n{}\n", clean(h)),
            Block::Line(l) => out += &format!("  {}\n", clean(l)),
            Block::Table { header, rows } => {
                let head: Vec<String> = header.iter().map(|h| h.to_string()).collect();
                let all: Vec<Vec<String>> = std::iter::once(&head)
                    .chain(rows)
                    .map(|r| r.iter().map(|c| clean(c)).collect())
                    .collect();
                let widths: Vec<usize> = (0..head.len())
                    .map(|c| all.iter().map(|r| r[c].chars().count()).max().unwrap_or(0))
                    .collect();
                for row in all {
                    let cells: Vec<String> = row
                        .iter()
                        .zip(&widths)
                        .map(|(cell, w)| format!("{cell:<w$}"))
                        .collect();
                    out += &format!("  {}\n", cells.join("  ").trim_end());
                }
            }
        }
    }
    out
}

pub fn markdown(blocks: &[Block]) -> String {
    let mut out = String::new();
    for block in blocks {
        match block {
            Block::Title(t) => out += &format!("### {}\n\n", md(t)),
            Block::Heading(h) => out += &format!("\n#### {}\n\n", md(h)),
            Block::Line(l) => out += &format!("- {}\n", md(l)),
            Block::Table { header, rows } => {
                out += &format!("| {} |\n", header.join(" | "));
                out += &format!("|{}\n", "---|".repeat(header.len()));
                for row in rows {
                    let cells: Vec<String> = row.iter().map(|c| md(c)).collect();
                    out += &format!("| {} |\n", cells.join(" | "));
                }
                out += "\n";
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<Block> {
        vec![
            Block::Title("t".into()),
            Block::Table {
                header: vec!["a", "bb"],
                rows: vec![vec!["xyz".into(), "1|2".into()]],
            },
        ]
    }

    #[test]
    fn aligns_text_columns() {
        assert_eq!(text(&sample()), "t\n  a    bb\n  xyz  1|2\n");
    }

    #[test]
    fn escapes_markdown_pipes() {
        assert_eq!(
            markdown(&sample()),
            "### t\n\n| a | bb |\n|---|---|\n| xyz | 1\\|2 |\n\n"
        );
    }

    const EVIL: &str = "x\r\n::error::pwned | `y` <b>&";

    #[test]
    fn trace_text_stays_on_its_line() {
        let blocks = [
            Block::Line(EVIL.into()),
            Block::Table {
                header: vec!["a"],
                rows: vec![vec![EVIL.into()]],
            },
        ];
        let out = text(&blocks);
        assert_eq!(out.lines().count(), 3);
        assert!(out.contains(r"x\u{d}\u{a}::error::pwned"));
        assert!(!out.lines().any(|l| l.trim_start().starts_with("::")));
    }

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

    #[test]
    fn trace_text_cannot_add_markdown() {
        let out = markdown(&[Block::Table {
            header: vec!["a"],
            rows: vec![vec![EVIL.into()]],
        }]);
        // header, separator, the one row, the blank line ending the table
        assert_eq!(out.lines().count(), 4);
        assert_eq!(
            out.lines().nth(2),
            Some(r"| x\\u{d}\\u{a}::error::pwned \| \`y\` \<b\>\& |")
        );
    }
}
