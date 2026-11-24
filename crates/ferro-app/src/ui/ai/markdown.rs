//! The small Markdown subset AI Console answers are drawn with: headings,
//! paragraphs, bullet and numbered lists, fenced code blocks, tables, rules,
//! and inline **bold**, *italic* and `code`. An unclosed fence (an answer
//! still streaming) runs to the end.

use crate::theme;
use eframe::egui::{self, text::LayoutJob, FontId, RichText, TextFormat};

/// One chunk of an answer (a Markdown block).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Chunk {
    /// Joined lines of text.
    Paragraph(String),
    /// `#`…`###` heading: level (1–3) and text.
    Heading(u8, String),
    /// `-`, `*` or `+` items.
    Bullets(Vec<String>),
    /// `1.` items: the number as written and the text.
    Numbered(Vec<(String, String)>),
    /// Fenced code: language (may be empty) and text.
    Code { lang: String, text: String },
    /// `|`-separated rows (the `---` row dropped); the first row is the header.
    Table(Vec<Vec<String>>),
    /// `---`.
    Rule,
}

fn bullet(line: &str) -> Option<&str> {
    let t = line.trim_start();
    ["- ", "* ", "+ "]
        .iter()
        .find_map(|m| t.strip_prefix(m))
        .map(str::trim)
}

fn numbered(line: &str) -> Option<(String, String)> {
    let t = line.trim_start();
    let digits: String = t.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() || digits.len() > 3 {
        return None;
    }
    let rest = &t[digits.len()..];
    let rest = rest
        .strip_prefix(". ")
        .or_else(|| rest.strip_prefix(") "))?;
    Some((digits, rest.trim().to_string()))
}

fn is_rule(line: &str) -> bool {
    let t = line.trim();
    t.len() >= 3 && (t.chars().all(|c| c == '-') || t.chars().all(|c| c == '*'))
}

fn table_cells(line: &str) -> Vec<String> {
    line.trim()
        .trim_matches('|')
        .split('|')
        .map(|c| c.trim().to_string())
        .collect()
}

fn is_table_separator(line: &str) -> bool {
    let t = line.trim();
    t.starts_with('|') && t.contains('-') && t.chars().all(|c| "|-: ".contains(c))
}

/// Split `src` into chunks.
pub fn blocks(src: &str) -> Vec<Chunk> {
    let mut out = Vec::new();
    let mut para: Vec<&str> = Vec::new();
    let lines: Vec<&str> = src.lines().collect();
    let flush = |para: &mut Vec<&str>, out: &mut Vec<Chunk>| {
        if !para.is_empty() {
            out.push(Chunk::Paragraph(para.join(" ")));
            para.clear();
        }
    };
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim();
        if let Some(lang) = t.strip_prefix("```") {
            flush(&mut para, &mut out);
            let mut code = Vec::new();
            i += 1;
            while i < lines.len() && !lines[i].trim_start().starts_with("```") {
                code.push(lines[i]);
                i += 1;
            }
            out.push(Chunk::Code {
                lang: lang.trim().to_string(),
                text: code.join("\n"),
            });
            i += 1;
            continue;
        }
        if t.is_empty() {
            flush(&mut para, &mut out);
        } else if t.starts_with('#') {
            flush(&mut para, &mut out);
            let level = t.chars().take_while(|c| *c == '#').count();
            let text = t[level..].trim().to_string();
            out.push(Chunk::Heading(level.clamp(1, 3) as u8, text));
        } else if is_rule(t) && bullet(t).is_none() {
            flush(&mut para, &mut out);
            out.push(Chunk::Rule);
        } else if bullet(line).is_some() {
            flush(&mut para, &mut out);
            let mut items = Vec::new();
            while let Some(b) = lines.get(i).and_then(|l| bullet(l)) {
                items.push(b.to_string());
                i += 1;
            }
            out.push(Chunk::Bullets(items));
            continue;
        } else if numbered(line).is_some() {
            flush(&mut para, &mut out);
            let mut items = Vec::new();
            while let Some(n) = lines.get(i).and_then(|l| numbered(l)) {
                items.push(n);
                i += 1;
            }
            out.push(Chunk::Numbered(items));
            continue;
        } else if t.starts_with('|') {
            flush(&mut para, &mut out);
            let mut rows = Vec::new();
            while let Some(l) = lines.get(i).filter(|l| l.trim().starts_with('|')) {
                if !is_table_separator(l) {
                    rows.push(table_cells(l));
                }
                i += 1;
            }
            out.push(Chunk::Table(rows));
            continue;
        } else {
            para.push(t);
        }
        i += 1;
    }
    flush(&mut para, &mut out);
    out
}

/// A run of inline text with one style.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Span {
    /// The text.
    pub text: String,
    /// `**bold**`.
    pub bold: bool,
    /// `*italic*` or `_italic_`.
    pub italic: bool,
    /// `` `code` ``.
    pub code: bool,
}

/// Split one line into styled spans. Unmatched markers stay as text.
pub fn spans(line: &str) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    let mut cur = String::new();
    let (mut bold, mut italic) = (false, false);
    let chars: Vec<char> = line.chars().collect();
    let closes = |from: usize, pat: &[char]| -> bool {
        (from..chars.len()).any(|j| chars[j..].starts_with(pat))
    };
    let push = |out: &mut Vec<Span>, cur: &mut String, bold, italic, code| {
        if !cur.is_empty() {
            out.push(Span {
                text: std::mem::take(cur),
                bold,
                italic,
                code,
            });
        }
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '`' && closes(i + 1, &['`']) {
            push(&mut out, &mut cur, bold, italic, false);
            let mut j = i + 1;
            while chars[j] != '`' {
                cur.push(chars[j]);
                j += 1;
            }
            push(&mut out, &mut cur, false, false, true);
            i = j + 1;
            continue;
        }
        if c == '*' && chars.get(i + 1) == Some(&'*') {
            if bold || closes(i + 2, &['*', '*']) {
                push(&mut out, &mut cur, bold, italic, false);
                bold = !bold;
            } else {
                cur.push_str("**");
            }
            i += 2;
            continue;
        }
        let word_edge = |k: usize| k >= chars.len() || !chars[k].is_alphanumeric();
        let marker = c == '*' || (c == '_' && (italic || (i == 0 || word_edge(i - 1))));
        if marker
            && (italic
                || (closes(i + 1, &[c]) && chars.get(i + 1).is_some_and(|n| !n.is_whitespace())))
        {
            push(&mut out, &mut cur, bold, italic, false);
            italic = !italic;
            i += 1;
            continue;
        }
        cur.push(c);
        i += 1;
    }
    push(&mut out, &mut cur, bold, italic, false);
    out
}

fn job(ui: &egui::Ui, text: &str, size: f32, strong: bool) -> LayoutJob {
    let t = theme::of(ui);
    let mut job = LayoutJob::default();
    for s in spans(text) {
        let mut f = TextFormat {
            font_id: if s.code {
                FontId::monospace(size - 1.0)
            } else {
                FontId::proportional(size)
            },
            color: if s.bold || strong {
                t.text
            } else {
                ui.visuals().text_color()
            },
            italics: s.italic,
            ..Default::default()
        };
        if s.code {
            f.background = t.primary_tint;
            f.color = t.primary_deep;
        }
        if s.bold || strong {
            // The default fonts have no bold face: a slightly larger,
            // full-strength text stands in.
            f.font_id.size += 0.4;
        }
        job.append(&s.text, 0.0, f);
    }
    job.wrap.max_width = ui.available_width();
    job
}

/// Size of answer text, in points.
pub const TEXT_SIZE: f32 = 13.0;

/// Draw `src` as Markdown into `ui`.
pub fn show(ui: &mut egui::Ui, src: &str) {
    let t = theme::of(ui);
    ui.spacing_mut().item_spacing.y = 6.0;
    for (n, b) in blocks(src).iter().enumerate() {
        match b {
            Chunk::Paragraph(p) => {
                let j = job(ui, p, TEXT_SIZE, false);
                ui.add(egui::Label::new(j).wrap().selectable(true));
            }
            Chunk::Heading(level, h) => {
                let size = TEXT_SIZE + f32::from(4 - level.min(&3)) * 1.5;
                let j = job(ui, h, size, true);
                ui.add(egui::Label::new(j).wrap().selectable(true));
            }
            Chunk::Bullets(items) => {
                for it in items {
                    list_item(ui, "•", it);
                }
            }
            Chunk::Numbered(items) => {
                for (num, it) in items {
                    list_item(ui, &format!("{num}."), it);
                }
            }
            Chunk::Code { lang, text } => {
                egui::Frame::new()
                    .fill(t.primary_tint)
                    .corner_radius(8.0)
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            if !lang.is_empty() {
                                ui.label(RichText::new(lang).small().color(t.text_weak));
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(RichText::new("Copy").small())
                                                .frame(false),
                                        )
                                        .on_hover_text("Copy the code")
                                        .clicked()
                                    {
                                        ui.ctx().copy_text(text.clone());
                                    }
                                },
                            );
                        });
                        egui::ScrollArea::horizontal()
                            .id_salt(("ai_code", n, text.len()))
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(text)
                                            .font(FontId::monospace(TEXT_SIZE - 1.5))
                                            .color(t.text),
                                    )
                                    .extend()
                                    .selectable(true),
                                );
                            });
                    });
            }
            Chunk::Table(rows) => {
                egui::ScrollArea::horizontal()
                    .id_salt(("ai_table", n, rows.len()))
                    .show(ui, |ui| {
                        egui::Grid::new(("ai_table_grid", n, rows.len()))
                            .striped(true)
                            .spacing([12.0, 4.0])
                            .show(ui, |ui| {
                                for (r, row) in rows.iter().enumerate() {
                                    for cell in row {
                                        let j = job(ui, cell, TEXT_SIZE - 1.0, r == 0);
                                        ui.add(egui::Label::new(j).selectable(true));
                                    }
                                    ui.end_row();
                                }
                            });
                    });
            }
            Chunk::Rule => {
                ui.separator();
            }
        }
    }
}

fn list_item(ui: &mut egui::Ui, marker: &str, text: &str) {
    let t = theme::of(ui);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.add_space(6.0);
        ui.label(RichText::new(marker).size(TEXT_SIZE).color(t.primary));
        let j = job(ui, text, TEXT_SIZE, false);
        ui.add(egui::Label::new(j).wrap().selectable(true));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_cover_the_subset() {
        let src = "# Title\nFirst line\nsame paragraph\n\n- a\n* b\n\n1. one\n2) two\n\n```rust\nlet x = 1;\n```\n---\n| L | n |\n|---|--:|\n| L1 | 2 |\nend";
        assert_eq!(
            blocks(src),
            vec![
                Chunk::Heading(1, "Title".into()),
                Chunk::Paragraph("First line same paragraph".into()),
                Chunk::Bullets(vec!["a".into(), "b".into()]),
                Chunk::Numbered(vec![("1".into(), "one".into()), ("2".into(), "two".into())]),
                Chunk::Code {
                    lang: "rust".into(),
                    text: "let x = 1;".into()
                },
                Chunk::Rule,
                Chunk::Table(vec![
                    vec!["L".into(), "n".into()],
                    vec!["L1".into(), "2".into()]
                ]),
                Chunk::Paragraph("end".into()),
            ]
        );
    }

    #[test]
    fn unclosed_fence_runs_to_the_end() {
        assert_eq!(
            blocks("Here:\n```\nline 1\nline 2"),
            vec![
                Chunk::Paragraph("Here:".into()),
                Chunk::Code {
                    lang: String::new(),
                    text: "line 1\nline 2".into()
                }
            ]
        );
    }

    #[test]
    fn degenerate_inputs() {
        assert_eq!(blocks(""), vec![]);
        assert_eq!(blocks("\n\n  \n"), vec![]);
        assert_eq!(
            blocks("```"),
            vec![Chunk::Code {
                lang: String::new(),
                text: String::new()
            }]
        );
        // "1.5 m" and "-x" are not list items.
        assert_eq!(
            blocks("1.5 m wall"),
            vec![Chunk::Paragraph("1.5 m wall".into())]
        );
        assert_eq!(blocks("-x"), vec![Chunk::Paragraph("-x".into())]);
        assert_eq!(
            blocks("####### deep"),
            vec![Chunk::Heading(3, "deep".into())]
        );
    }

    fn s(text: &str, bold: bool, italic: bool, code: bool) -> Span {
        Span {
            text: text.into(),
            bold,
            italic,
            code,
        }
    }

    #[test]
    fn inline_styles() {
        assert_eq!(
            spans("a **b** *c* `d` e"),
            vec![
                s("a ", false, false, false),
                s("b", true, false, false),
                s(" ", false, false, false),
                s("c", false, true, false),
                s(" ", false, false, false),
                s("d", false, false, true),
                s(" e", false, false, false),
            ]
        );
        assert_eq!(
            spans("`**not bold**`"),
            vec![s("**not bold**", false, false, true)]
        );
    }

    #[test]
    fn unmatched_markers_stay_text() {
        assert_eq!(
            spans("2 * 3 = 6"),
            vec![s("2 * 3 = 6", false, false, false)]
        );
        assert_eq!(spans("a `b"), vec![s("a `b", false, false, false)]);
        assert_eq!(spans("**open"), vec![s("**open", false, false, false)]);
        assert_eq!(
            spans("create_wall_type"),
            vec![s("create_wall_type", false, false, false)]
        );
        assert_eq!(spans(""), vec![]);
    }
}
