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

use crate::escape::{clean, md};
use std::fmt::Write;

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

/// Widest cell character count per column across `rows`, at least `min_widths`.
pub fn column_widths(cols: usize, rows: &[Vec<String>], min_widths: &[usize]) -> Vec<usize> {
    let mut widths: Vec<usize> = (0..cols)
        .map(|c| min_widths.get(c).copied().unwrap_or(0))
        .collect();
    for row in rows {
        for (w, cell) in widths.iter_mut().zip(row) {
            *w = (*w).max(cell.chars().count());
        }
    }
    widths
}

/// A first guess at the rendered size: most reports fit without regrowing.
fn rendered_len(blocks: &[Block]) -> usize {
    let rows = |b: &Block| match b {
        Block::Table { rows, .. } => rows.len() + 2,
        _ => 1,
    };
    blocks.iter().map(rows).sum::<usize>() * 80
}

pub fn text(blocks: &[Block]) -> String {
    let mut out = String::with_capacity(rendered_len(blocks));
    for block in blocks {
        match block {
            Block::Title(t) => {
                let _ = writeln!(out, "{}", clean(t));
            }
            Block::Heading(h) => {
                let _ = writeln!(out, "\n{}", clean(h));
            }
            Block::Line(l) => {
                let _ = writeln!(out, "  {}", clean(l));
            }
            Block::Table { header, rows } => {
                let head: Vec<String> = header.iter().map(|h| h.to_string()).collect();
                let all: Vec<Vec<String>> = std::iter::once(&head)
                    .chain(rows)
                    .map(|r| r.iter().map(|c| clean(c)).collect())
                    .collect();
                let widths = column_widths(head.len(), &all, &[]);
                for row in all {
                    out.push_str("  ");
                    let start = out.len();
                    for (i, (cell, w)) in row.iter().zip(&widths).enumerate() {
                        let gap = if i == 0 { "" } else { "  " };
                        let _ = write!(out, "{gap}{cell:<w$}");
                    }
                    let kept = out[start..].trim_end().len();
                    out.truncate(start + kept);
                    out.push('\n');
                }
            }
        }
    }
    out
}

pub fn markdown(blocks: &[Block]) -> String {
    let mut out = String::with_capacity(rendered_len(blocks));
    for block in blocks {
        match block {
            Block::Title(t) => {
                let _ = write!(out, "### {}\n\n", md(t));
            }
            Block::Heading(h) => {
                let _ = write!(out, "\n#### {}\n\n", md(h));
            }
            Block::Line(l) => {
                let _ = writeln!(out, "- {}", md(l));
            }
            Block::Table { header, rows } => {
                let _ = writeln!(out, "| {} |", header.join(" | "));
                out.push('|');
                (0..header.len()).for_each(|_| out.push_str("---|"));
                out.push('\n');
                for row in rows {
                    out.push_str("| ");
                    for (i, cell) in row.iter().enumerate() {
                        out.push_str(if i == 0 { "" } else { " | " });
                        out.push_str(&md(cell));
                    }
                    out.push_str(" |\n");
                }
                out.push('\n');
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
