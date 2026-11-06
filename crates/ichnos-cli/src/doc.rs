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

pub enum Block {
    Title(String),
    Heading(String),
    Line(String),
    Table {
        header: Vec<&'static str>,
        rows: Vec<Vec<String>>,
    },
}

pub fn text(blocks: &[Block]) -> String {
    let mut out = String::new();
    for block in blocks {
        match block {
            Block::Title(t) => out += &format!("{t}\n"),
            Block::Heading(h) => out += &format!("\n{h}\n"),
            Block::Line(l) => out += &format!("  {l}\n"),
            Block::Table { header, rows } => {
                let head: Vec<String> = header.iter().map(|h| h.to_string()).collect();
                let all: Vec<&Vec<String>> = std::iter::once(&head).chain(rows).collect();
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
            Block::Title(t) => out += &format!("### {t}\n\n"),
            Block::Heading(h) => out += &format!("\n#### {h}\n\n"),
            Block::Line(l) => out += &format!("- {l}\n"),
            Block::Table { header, rows } => {
                out += &format!("| {} |\n", header.join(" | "));
                out += &format!("|{}\n", "---|".repeat(header.len()));
                for row in rows {
                    let cells: Vec<String> = row.iter().map(|c| c.replace('|', "\\|")).collect();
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
}
