//! Rich-text mode on top of `gtk::TextBuffer` + `gtk::TextView`.
//!
//! Supported Markdown (H1–H3, `- [ ]`/`- [x]` checkboxes, `-`/`1.` lists,
//! **bold**, *italic*) is loaded as GTK `TextTag`s and anchored
//! `gtk::CheckButton` widgets without exposing Markdown syntax. Unsupported
//! Markdown blocks and inline spans are tagged `rich-raw-*` and kept
//! verbatim so saving never loses anything.

use std::rc::Rc;

use elavo_notes_core::rich::{parse_inline, LineKind, RichDoc, RichLine, Span};
use gtk::prelude::*;
use gtk::{gdk, pango};

pub const TAG_H1: &str = "rich-h1";
pub const TAG_H2: &str = "rich-h2";
pub const TAG_H3: &str = "rich-h3";
pub const TAG_BOLD: &str = "rich-bold";
pub const TAG_ITALIC: &str = "rich-italic";
pub const TAG_CODE: &str = "rich-code";
pub const TAG_QUOTE: &str = "rich-quote";
pub const TAG_DONE: &str = "rich-done";
pub const TAG_BULLET: &str = "rich-bullet";
pub const TAG_NUMBER: &str = "rich-number";
pub const TAG_BULLET_STAR: &str = "rich-bullet-star";
/// Applied to the checkbox anchor only. GTK places a TextView child so
/// the widget's bottom sits on the baseline (`shape y = -height` in
/// gtktextlayout.c). The 22px circle's center is then about 11px above
/// the baseline, while the 15px editor font's x-height center is about
/// 4px above it. A 7px downward shift (negative rise) lines them up.
pub const TAG_CHECK_ANCHOR: &str = "rich-check-anchor";
const CHECK_ANCHOR_RISE: i32 = -7 * 1024 * 72 / 96;
/// Extra space around a list line. The editor's default is 0px above and
/// 3px below; these replace that (GTK tags override, they don't add) so
/// a list line gets 4px above and 6px below — 7px more than before, in
/// line with Apple Notes, without moving the checkbox relative to the text.
const LIST_PIXELS_ABOVE: i32 = 4;
const LIST_PIXELS_BELOW: i32 = 6;
pub const TAG_RAW_BLOCK: &str = "rich-raw-block";
pub const TAG_RAW_INLINE: &str = "rich-raw-inline";
pub const TAG_INDENT_2: &str = "rich-indent-2";
pub const TAG_INDENT_4: &str = "rich-indent-4";
pub const TAG_INDENT_6: &str = "rich-indent-6";
pub const TAG_INDENT_8: &str = "rich-indent-8";
pub const TAG_INDENT_TAB: &str = "rich-indent-tab";
/// Display only: the note's first line is drawn large and bold, like its
/// title in the list. It is never written to disk.
pub const TAG_TITLE: &str = "rich-title";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FormatState {
    pub heading: Option<u8>,
    pub bullet: bool,
    pub number: bool,
    pub task: bool,
    pub bold: bool,
    pub italic: bool,
    pub raw_block: bool,
}

pub fn install_tags(buffer: &gtk::TextBuffer) {
    let table = buffer.tag_table();
    let add = |tag: gtk::TextTag| {
        if table.lookup(&tag.name().unwrap_or_default()).is_none() {
            table.add(&tag);
        }
    };
    add(gtk::TextTag::builder().name(TAG_H1).scale(1.65).weight(800).pixels_above_lines(6).pixels_below_lines(4).build());
    add(gtk::TextTag::builder().name(TAG_H2).scale(1.32).weight(700).pixels_above_lines(8).pixels_below_lines(2).build());
    add(gtk::TextTag::builder().name(TAG_H3).scale(1.12).weight(700).pixels_above_lines(6).pixels_below_lines(2).build());
    add(gtk::TextTag::builder().name(TAG_BOLD).weight(700).build());
    add(gtk::TextTag::builder().name(TAG_ITALIC).style(pango::Style::Italic).build());
    add(gtk::TextTag::builder()
        .name(TAG_CODE)
        .family("monospace")
        .scale(0.92)
        .background_rgba(&gdk::RGBA::new(0.5, 0.5, 0.5, 0.16))
        .build());
    add(gtk::TextTag::builder()
        .name(TAG_QUOTE)
        .style(pango::Style::Italic)
        .foreground_rgba(&gdk::RGBA::new(0.6, 0.6, 0.62, 1.0))
        .build());
    add(gtk::TextTag::builder()
        .name(TAG_DONE)
        .foreground_rgba(&gdk::RGBA::new(0.5, 0.5, 0.52, 1.0))
        .build());
    add(gtk::TextTag::builder()
        .name(TAG_BULLET)
        .weight(700)
        .foreground_rgba(&gdk::RGBA::new(0.65, 0.65, 0.7, 1.0))
        .pixels_above_lines(LIST_PIXELS_ABOVE)
        .pixels_below_lines(LIST_PIXELS_BELOW)
        .build());
    add(gtk::TextTag::builder()
        .name(TAG_NUMBER)
        .weight(600)
        .foreground_rgba(&gdk::RGBA::new(0.65, 0.65, 0.7, 1.0))
        .pixels_above_lines(LIST_PIXELS_ABOVE)
        .pixels_below_lines(LIST_PIXELS_BELOW)
        .build());
    add(gtk::TextTag::builder().name(TAG_BULLET_STAR).build());
    add(gtk::TextTag::builder().name(TAG_CHECK_ANCHOR).rise(CHECK_ANCHOR_RISE).pixels_above_lines(LIST_PIXELS_ABOVE).pixels_below_lines(LIST_PIXELS_BELOW).build());
    add(gtk::TextTag::builder().name(TAG_RAW_BLOCK).build());
    add(gtk::TextTag::builder().name(TAG_RAW_INLINE).build());
    add(gtk::TextTag::builder().name(TAG_INDENT_2).left_margin(24).build());
    add(gtk::TextTag::builder().name(TAG_INDENT_4).left_margin(48).build());
    add(gtk::TextTag::builder().name(TAG_INDENT_6).left_margin(72).build());
    add(gtk::TextTag::builder().name(TAG_INDENT_8).left_margin(96).build());
    add(gtk::TextTag::builder().name(TAG_INDENT_TAB).left_margin(24).build());
    // Last, so it outranks the heading sizes.
    add(gtk::TextTag::builder().name(TAG_TITLE).scale(1.85).weight(800).pixels_below_lines(8).build());
}

/// Draw the first line as the note's title (and nothing else).
pub fn style_title(buffer: &gtk::TextBuffer) {
    let (start, end) = buffer.bounds();
    buffer.remove_tag_by_name(TAG_TITLE, &start, &end);
    let (first, last) = line_bounds(buffer, 0);
    if first < last {
        buffer.apply_tag_by_name(TAG_TITLE, &first, &last);
    }
}

fn indent_tag_for(indent: &str) -> Option<&'static str> {
    match indent {
        "  " => Some(TAG_INDENT_2),
        "    " => Some(TAG_INDENT_4),
        "      " => Some(TAG_INDENT_6),
        "        " => Some(TAG_INDENT_8),
        "\t" => Some(TAG_INDENT_TAB),
        _ => None,
    }
}

fn read_indent(iter: &gtk::TextIter, table: &gtk::TextTagTable) -> String {
    for (name, val) in [
        (TAG_INDENT_2, "  "),
        (TAG_INDENT_4, "    "),
        (TAG_INDENT_6, "      "),
        (TAG_INDENT_8, "        "),
        (TAG_INDENT_TAB, "\t"),
    ] {
        if let Some(tag) = table.lookup(name) {
            if iter.has_tag(&tag) {
                return val.to_string();
            }
        }
    }
    String::new()
}

fn has_tag_named(iter: &gtk::TextIter, table: &gtk::TextTagTable, name: &str) -> bool {
    table.lookup(name).is_some_and(|tag| iter.has_tag(&tag))
}

fn line_has_tag(start: &gtk::TextIter, end: &gtk::TextIter, table: &gtk::TextTagTable, name: &str) -> bool {
    let Some(tag) = table.lookup(name) else { return false };
    let mut it = *start;
    loop {
        if it.has_tag(&tag) {
            return true;
        }
        if it >= *end || !it.forward_char() {
            break;
        }
    }
    false
}

fn line_bounds(buffer: &gtk::TextBuffer, line: i32) -> (gtk::TextIter, gtk::TextIter) {
    let start = buffer.iter_at_line(line).unwrap_or_else(|| buffer.end_iter());
    let mut end = start;
    if !end.ends_line() {
        end.forward_to_line_end();
    }
    (start, end)
}

pub fn attach_checkbox(
    view: &gtk::TextView,
    buffer: &gtk::TextBuffer,
    iter: &mut gtk::TextIter,
    checked: bool,
    star_marker: bool,
    on_toggle: Rc<dyn Fn()>,
) {
    let offset_before = iter.offset();
    let anchor = buffer.create_child_anchor(iter);
    let cb = gtk::CheckButton::new();
    cb.set_active(checked);
    cb.set_focusable(false);
    cb.set_valign(gtk::Align::Center);
    cb.add_css_class("en-check");
    view.add_child_at_anchor(&cb, &anchor);
    let a = buffer.iter_at_offset(offset_before);
    let b = buffer.iter_at_offset(offset_before + 1);
    buffer.apply_tag_by_name(TAG_CHECK_ANCHOR, &a, &b);
    if star_marker {
        buffer.apply_tag_by_name(TAG_BULLET_STAR, &a, &b);
    }

    let buf_weak = buffer.downgrade();
    let anchor_weak = anchor.downgrade();
    cb.connect_toggled(move |btn| {
        let (Some(buf), Some(anchor)) = (buf_weak.upgrade(), anchor_weak.upgrade()) else {
            return;
        };
        let mut after = buf.iter_at_child_anchor(&anchor);
        if after.forward_char() {
            let mut end = after;
            if !end.ends_line() {
                end.forward_to_line_end();
            }
            if btn.is_active() {
                buf.apply_tag_by_name(TAG_DONE, &after, &end);
            } else {
                buf.remove_tag_by_name(TAG_DONE, &after, &end);
            }
        }
        on_toggle();
    });
}

/// Load a Markdown document into `view`/`buffer` in Rich mode.
pub fn load(view: &gtk::TextView, buffer: &gtk::TextBuffer, markdown: &str, on_toggle: Rc<dyn Fn()>) {
    install_tags(buffer);
    buffer.set_text("");
    let doc = RichDoc::parse(markdown);
    let mut in_fence = false;

    for (idx, line) in doc.lines.iter().enumerate() {
        if idx > 0 {
            let mut end = buffer.end_iter();
            buffer.insert(&mut end, "\n");
        }
        let line_start_off = buffer.end_iter().offset();

        match &line.kind {
            LineKind::Task { indent, marker, checked, .. } => {
                let mut end = buffer.end_iter();
                attach_checkbox(view, buffer, &mut end, *checked, *marker == '*', on_toggle.clone());
                insert_spans(buffer, &line.spans);
                let line_start = buffer.iter_at_offset(line_start_off);
                let line_end = buffer.end_iter();
                if *checked {
                    let mut after = buffer.iter_at_offset(line_start_off);
                    if after.forward_char() {
                        buffer.apply_tag_by_name(TAG_DONE, &after, &line_end);
                    }
                }
                if let Some(tag) = indent_tag_for(indent) {
                    buffer.apply_tag_by_name(tag, &line_start, &line_end);
                }
            }
            LineKind::Bullet { indent, marker } => {
                let mut end = buffer.end_iter();
                buffer.insert(&mut end, "• ");
                let a = buffer.iter_at_offset(line_start_off);
                let b = buffer.iter_at_offset(line_start_off + 2);
                buffer.apply_tag_by_name(TAG_BULLET, &a, &b);
                if *marker == '*' {
                    buffer.apply_tag_by_name(TAG_BULLET_STAR, &a, &b);
                }
                insert_spans(buffer, &line.spans);
                if let Some(tag) = indent_tag_for(indent) {
                    let line_start = buffer.iter_at_offset(line_start_off);
                    let line_end = buffer.end_iter();
                    buffer.apply_tag_by_name(tag, &line_start, &line_end);
                }
            }
            LineKind::Number { indent, number } => {
                let prefix = format!("{number}. ");
                let prefix_chars = prefix.chars().count() as i32;
                let mut end = buffer.end_iter();
                buffer.insert(&mut end, &prefix);
                let a = buffer.iter_at_offset(line_start_off);
                let b = buffer.iter_at_offset(line_start_off + prefix_chars);
                buffer.apply_tag_by_name(TAG_NUMBER, &a, &b);
                insert_spans(buffer, &line.spans);
                if let Some(tag) = indent_tag_for(indent) {
                    let line_start = buffer.iter_at_offset(line_start_off);
                    let line_end = buffer.end_iter();
                    buffer.apply_tag_by_name(tag, &line_start, &line_end);
                }
            }
            LineKind::Heading(level) => {
                insert_spans(buffer, &line.spans);
                let line_start = buffer.iter_at_offset(line_start_off);
                let line_end = buffer.end_iter();
                let tag = match level {
                    1 => TAG_H1,
                    2 => TAG_H2,
                    _ => TAG_H3,
                };
                buffer.apply_tag_by_name(tag, &line_start, &line_end);
            }
            LineKind::Raw => {
                let raw_text: String = line.spans.iter().map(|s| s.text.as_str()).collect();
                let trimmed = raw_text.trim_start();
                let is_fence = trimmed.starts_with("```") || trimmed.starts_with("~~~");
                let mut end = buffer.end_iter();
                buffer.insert(&mut end, &raw_text);
                let line_start = buffer.iter_at_offset(line_start_off);
                let line_end = buffer.end_iter();
                buffer.apply_tag_by_name(TAG_RAW_BLOCK, &line_start, &line_end);
                if is_fence {
                    buffer.apply_tag_by_name(TAG_CODE, &line_start, &line_end);
                    in_fence = !in_fence;
                } else if in_fence || raw_text.starts_with("    ") || raw_text.starts_with('\t') {
                    buffer.apply_tag_by_name(TAG_CODE, &line_start, &line_end);
                } else if trimmed.starts_with('>') {
                    buffer.apply_tag_by_name(TAG_QUOTE, &line_start, &line_end);
                }
            }
            LineKind::Paragraph => {
                insert_spans(buffer, &line.spans);
            }
        }
    }
    style_title(buffer);
}

fn insert_spans(buffer: &gtk::TextBuffer, spans: &[Span]) {
    for span in spans {
        if span.text.is_empty() {
            continue;
        }
        let start_off = buffer.end_iter().offset();
        let mut end = buffer.end_iter();
        buffer.insert(&mut end, &span.text);
        let a = buffer.iter_at_offset(start_off);
        let b = buffer.end_iter();
        if span.bold {
            buffer.apply_tag_by_name(TAG_BOLD, &a, &b);
        }
        if span.italic {
            buffer.apply_tag_by_name(TAG_ITALIC, &a, &b);
        }
        if span.raw {
            buffer.apply_tag_by_name(TAG_RAW_INLINE, &a, &b);
            if span.text.starts_with('`') {
                buffer.apply_tag_by_name(TAG_CODE, &a, &b);
            }
        }
    }
}

/// Read the `TextBuffer` back into plain Markdown.
pub fn serialize(buffer: &gtk::TextBuffer) -> String {
    let table = buffer.tag_table();
    let count = buffer.line_count();
    let mut lines = Vec::with_capacity(count as usize);

    for line_idx in 0..count {
        let (start, end) = line_bounds(buffer, line_idx);
        let line_text = buffer.text(&start, &end, false).to_string();

        if line_has_tag(&start, &end, &table, TAG_RAW_BLOCK) {
            lines.push(RichLine { kind: LineKind::Raw, spans: vec![Span::raw(line_text)] });
            continue;
        }

        if let Some(anchor) = start.child_anchor() {
            let checked = anchor
                .widgets()
                .into_iter()
                .find_map(|w| w.downcast::<gtk::CheckButton>().ok())
                .is_some_and(|cb| cb.is_active());
            let marker = if has_tag_named(&start, &table, TAG_BULLET_STAR) { '*' } else { '-' };
            let indent = read_indent(&start, &table);
            let mut content_start = start;
            content_start.forward_char();
            let spans = read_spans(&content_start, &end, &table);
            lines.push(RichLine {
                kind: LineKind::Task {
                    indent,
                    marker,
                    checked,
                    check_char: if checked { 'x' } else { ' ' },
                },
                spans,
            });
            continue;
        }

        if line_text.starts_with("• ") && has_tag_named(&start, &table, TAG_BULLET) {
            let marker = if has_tag_named(&start, &table, TAG_BULLET_STAR) { '*' } else { '-' };
            let indent = read_indent(&start, &table);
            let mut content_start = start;
            content_start.forward_chars(2);
            let spans = read_spans(&content_start, &end, &table);
            lines.push(RichLine { kind: LineKind::Bullet { indent, marker }, spans });
            continue;
        }

        if has_tag_named(&start, &table, TAG_NUMBER) {
            if let Some((number, prefix_chars)) = parse_number_prefix(&line_text) {
                let indent = read_indent(&start, &table);
                let mut content_start = start;
                content_start.forward_chars(prefix_chars as i32);
                let spans = read_spans(&content_start, &end, &table);
                lines.push(RichLine { kind: LineKind::Number { indent, number }, spans });
                continue;
            }
        }

        if let Some(level) = heading_level(&start, &end, &table) {
            let spans = read_spans(&start, &end, &table);
            lines.push(RichLine { kind: LineKind::Heading(level), spans });
            continue;
        }

        let spans = read_spans(&start, &end, &table);
        lines.push(RichLine { kind: LineKind::Paragraph, spans });
    }

    RichDoc { lines }.serialize()
}

fn parse_number_prefix(text: &str) -> Option<(String, usize)> {
    let digits = text.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 || digits > 9 {
        return None;
    }
    text[digits..].starts_with(". ").then(|| (text[..digits].to_string(), digits + 2))
}

fn heading_level(start: &gtk::TextIter, end: &gtk::TextIter, table: &gtk::TextTagTable) -> Option<u8> {
    if line_has_tag(start, end, table, TAG_H1) {
        Some(1)
    } else if line_has_tag(start, end, table, TAG_H2) {
        Some(2)
    } else if line_has_tag(start, end, table, TAG_H3) {
        Some(3)
    } else {
        None
    }
}

fn read_spans(start: &gtk::TextIter, end: &gtk::TextIter, table: &gtk::TextTagTable) -> Vec<Span> {
    let bold_tag = table.lookup(TAG_BOLD);
    let italic_tag = table.lookup(TAG_ITALIC);
    let raw_tag = table.lookup(TAG_RAW_INLINE);
    let mut out: Vec<Span> = Vec::new();
    let mut it = *start;

    while it < *end {
        if it.child_anchor().is_some() {
            if !it.forward_char() {
                break;
            }
            continue;
        }
        let ch = it.char();
        let bold = bold_tag.as_ref().is_some_and(|t| it.has_tag(t));
        let italic = italic_tag.as_ref().is_some_and(|t| it.has_tag(t));
        let raw = raw_tag.as_ref().is_some_and(|t| it.has_tag(t));
        if let Some(last) = out.last_mut() {
            if last.bold == bold && last.italic == italic && last.raw == raw {
                last.text.push(ch);
            } else {
                out.push(Span { text: ch.to_string(), bold, italic, raw });
            }
        } else {
            out.push(Span { text: ch.to_string(), bold, italic, raw });
        }
        if !it.forward_char() {
            break;
        }
    }
    out
}

/// Extend line-level tags (headings, raw blocks, checked task strikethrough)
/// cleanly across the whole line after edits.
pub fn normalize_buffer(buffer: &gtk::TextBuffer) {
    let table = buffer.tag_table();
    let count = buffer.line_count();
    for line_idx in 0..count {
        let (start, end) = line_bounds(buffer, line_idx);
        if start == end {
            continue;
        }
        if let Some(anchor) = start.child_anchor() {
            let mut anchor_end = start;
            anchor_end.forward_char();
            buffer.apply_tag_by_name(TAG_CHECK_ANCHOR, &start, &anchor_end);
            let checked = anchor
                .widgets()
                .into_iter()
                .find_map(|w| w.downcast::<gtk::CheckButton>().ok())
                .is_some_and(|cb| cb.is_active());
            let mut after = start;
            if after.forward_char() {
                if checked {
                    buffer.apply_tag_by_name(TAG_DONE, &after, &end);
                } else {
                    buffer.remove_tag_by_name(TAG_DONE, &after, &end);
                }
            }
            continue;
        }
        for tag_name in [TAG_H1, TAG_H2, TAG_H3, TAG_RAW_BLOCK] {
            if line_has_tag(&start, &end, &table, tag_name) {
                buffer.apply_tag_by_name(tag_name, &start, &end);
            }
        }
    }
    style_title(buffer);
}

pub fn current_format_state(buffer: &gtk::TextBuffer) -> FormatState {
    let table = buffer.tag_table();
    let caret = buffer.iter_at_mark(&buffer.get_insert());
    let line_idx = caret.line();
    let (start, end) = line_bounds(buffer, line_idx);
    let line_text = buffer.text(&start, &end, false).to_string();

    let raw_block = line_has_tag(&start, &end, &table, TAG_RAW_BLOCK);
    let task = start.child_anchor().is_some();
    let bullet = !task && line_text.starts_with("• ") && has_tag_named(&start, &table, TAG_BULLET);
    let number = !task && !bullet && has_tag_named(&start, &table, TAG_NUMBER) && parse_number_prefix(&line_text).is_some();
    let heading = if !task && !bullet && !number && !raw_block { heading_level(&start, &end, &table) } else { None };

    let probe = if let Some((sel_a, sel_b)) = buffer.selection_bounds() {
        if sel_a < sel_b { sel_a } else { caret }
    } else if caret.line_offset() > 0 {
        let mut prev = caret;
        prev.backward_char();
        prev
    } else {
        caret
    };

    FormatState {
        heading,
        bullet,
        number,
        task,
        bold: has_tag_named(&probe, &table, TAG_BOLD),
        italic: has_tag_named(&probe, &table, TAG_ITALIC),
        raw_block,
    }
}

fn selected_line_range(buffer: &gtk::TextBuffer) -> (i32, i32) {
    if let Some((a, b)) = buffer.selection_bounds() {
        let start_line = a.line();
        let end_line = if b.starts_line() && b.line() > start_line { b.line() - 1 } else { b.line() };
        (start_line, end_line)
    } else {
        let line = buffer.iter_at_mark(&buffer.get_insert()).line();
        (line, line)
    }
}

fn prefix_char_len(buffer: &gtk::TextBuffer, line_idx: i32, table: &gtk::TextTagTable) -> usize {
    let (start, end) = line_bounds(buffer, line_idx);
    if start.child_anchor().is_some() {
        return 1;
    }
    let text = buffer.text(&start, &end, false).to_string();
    if text.starts_with("• ") && has_tag_named(&start, table, TAG_BULLET) {
        return 2;
    }
    if has_tag_named(&start, table, TAG_NUMBER) {
        if let Some((_, len)) = parse_number_prefix(&text) {
            return len;
        }
    }
    0
}

fn strip_line_formatting(buffer: &gtk::TextBuffer, line_idx: i32) {
    let table = buffer.tag_table();
    let (start, end) = line_bounds(buffer, line_idx);
    for tag in [TAG_H1, TAG_H2, TAG_H3, TAG_DONE, TAG_BULLET_STAR, TAG_INDENT_2, TAG_INDENT_4, TAG_INDENT_6, TAG_INDENT_8, TAG_INDENT_TAB] {
        buffer.remove_tag_by_name(tag, &start, &end);
    }
    let plen = prefix_char_len(buffer, line_idx, &table);
    if plen > 0 {
        let mut a = buffer.iter_at_line(line_idx).unwrap();
        let mut b = a;
        b.forward_chars(plen as i32);
        buffer.delete(&mut a, &mut b);
    }
}

pub fn set_heading(buffer: &gtk::TextBuffer, level: Option<u8>) {
    let table = buffer.tag_table();
    let (a, b) = selected_line_range(buffer);
    let all_same = level.is_some() && (a..=b).all(|l| {
        let (s, e) = line_bounds(buffer, l);
        heading_level(&s, &e, &table) == level
    });
    let target = if all_same { None } else { level };
    buffer.begin_user_action();
    for l in a..=b {
        let (s, e) = line_bounds(buffer, l);
        if line_has_tag(&s, &e, &table, TAG_RAW_BLOCK) {
            continue;
        }
        strip_line_formatting(buffer, l);
        if let Some(lv) = target {
            let (s, e) = line_bounds(buffer, l);
            let tag = match lv {
                1 => TAG_H1,
                2 => TAG_H2,
                _ => TAG_H3,
            };
            buffer.apply_tag_by_name(tag, &s, &e);
        }
    }
    buffer.end_user_action();
}

pub fn toggle_inline_tag(buffer: &gtk::TextBuffer, tag_name: &str) -> bool {
    let table = buffer.tag_table();
    if let Some((mut a, b)) = buffer.selection_bounds() {
        if a < b {
            let Some(tag) = table.lookup(tag_name) else { return false };
            let mut all_have = true;
            let mut has_any_char = false;
            let mut it = a;
            while it < b {
                if it.child_anchor().is_none() && !it.char().is_whitespace() {
                    has_any_char = true;
                    if !it.has_tag(&tag) {
                        all_have = false;
                        break;
                    }
                }
                if !it.forward_char() {
                    break;
                }
            }
            let enable = !(has_any_char && all_have);
            buffer.begin_user_action();
            while a < b {
                let line = a.line();
                let plen = prefix_char_len(buffer, line, &table) as i32;
                let line_start = buffer.iter_at_line(line).unwrap();
                let mut content_start = line_start;
                content_start.forward_chars(plen);
                let mut line_end = line_start;
                if !line_end.ends_line() {
                    line_end.forward_to_line_end();
                }
                let seg_a = if a > content_start { a } else { content_start };
                let seg_b = if b < line_end { b } else { line_end };
                if seg_a < seg_b && !line_has_tag(&line_start, &line_end, &table, TAG_RAW_BLOCK) {
                    if enable {
                        buffer.apply_tag_by_name(tag_name, &seg_a, &seg_b);
                    } else {
                        buffer.remove_tag_by_name(tag_name, &seg_a, &seg_b);
                    }
                }
                if !a.forward_line() {
                    break;
                }
            }
            buffer.end_user_action();
            return enable;
        }
    }
    false
}

pub fn toggle_bullet_list(buffer: &gtk::TextBuffer) {
    let table = buffer.tag_table();
    let (a, b) = selected_line_range(buffer);
    let all_bullet = (a..=b).all(|l| {
        let (s, e) = line_bounds(buffer, l);
        let text = buffer.text(&s, &e, false);
        text.starts_with("• ") && has_tag_named(&s, &table, TAG_BULLET)
    });
    buffer.begin_user_action();
    for l in a..=b {
        let (s, e) = line_bounds(buffer, l);
        if line_has_tag(&s, &e, &table, TAG_RAW_BLOCK) {
            continue;
        }
        strip_line_formatting(buffer, l);
        if !all_bullet {
            let mut ins = buffer.iter_at_line(l).unwrap();
            let off = ins.offset();
            buffer.insert(&mut ins, "• ");
            let x = buffer.iter_at_offset(off);
            let y = buffer.iter_at_offset(off + 2);
            buffer.apply_tag_by_name(TAG_BULLET, &x, &y);
        }
    }
    buffer.end_user_action();
}

pub fn toggle_numbered_list(buffer: &gtk::TextBuffer) {
    let table = buffer.tag_table();
    let (a, b) = selected_line_range(buffer);
    let all_num = (a..=b).all(|l| {
        let (s, e) = line_bounds(buffer, l);
        let text = buffer.text(&s, &e, false);
        has_tag_named(&s, &table, TAG_NUMBER) && parse_number_prefix(&text).is_some()
    });
    buffer.begin_user_action();
    let mut next_num = if a > 0 {
        let (ps, pe) = line_bounds(buffer, a - 1);
        let ptext = buffer.text(&ps, &pe, false);
        if has_tag_named(&ps, &table, TAG_NUMBER) {
            parse_number_prefix(&ptext).and_then(|(n, _)| n.parse::<u32>().ok()).unwrap_or(0) + 1
        } else {
            1
        }
    } else {
        1
    };
    for l in a..=b {
        let (s, e) = line_bounds(buffer, l);
        if line_has_tag(&s, &e, &table, TAG_RAW_BLOCK) {
            continue;
        }
        strip_line_formatting(buffer, l);
        if !all_num {
            let prefix = format!("{next_num}. ");
            let plen = prefix.chars().count() as i32;
            let mut ins = buffer.iter_at_line(l).unwrap();
            let off = ins.offset();
            buffer.insert(&mut ins, &prefix);
            let x = buffer.iter_at_offset(off);
            let y = buffer.iter_at_offset(off + plen);
            buffer.apply_tag_by_name(TAG_NUMBER, &x, &y);
            next_num += 1;
        }
    }
    buffer.end_user_action();
}

pub fn toggle_checklist(view: &gtk::TextView, buffer: &gtk::TextBuffer, on_toggle: Rc<dyn Fn()>) {
    let table = buffer.tag_table();
    let (a, b) = selected_line_range(buffer);
    let all_tasks = (a..=b).all(|l| buffer.iter_at_line(l).is_some_and(|s| s.child_anchor().is_some()));
    buffer.begin_user_action();
    for l in a..=b {
        let (s, e) = line_bounds(buffer, l);
        if line_has_tag(&s, &e, &table, TAG_RAW_BLOCK) {
            continue;
        }
        strip_line_formatting(buffer, l);
        if !all_tasks {
            let mut ins = buffer.iter_at_line(l).unwrap();
            attach_checkbox(view, buffer, &mut ins, false, false, on_toggle.clone());
        }
    }
    buffer.end_user_action();
}

pub fn toggle_current_checkbox(buffer: &gtk::TextBuffer) -> bool {
    let caret = buffer.iter_at_mark(&buffer.get_insert());
    let Some(start) = buffer.iter_at_line(caret.line()) else { return false };
    let Some(anchor) = start.child_anchor() else { return false };
    if let Some(cb) = anchor.widgets().into_iter().find_map(|w| w.downcast::<gtk::CheckButton>().ok()) {
        cb.set_active(!cb.is_active());
        return true;
    }
    false
}

/// Handle Enter and Backspace in Rich mode so lists, checklists and headings
/// behave naturally without typing Markdown syntax. Returns `true` if handled.
pub fn handle_key(
    view: &gtk::TextView,
    buffer: &gtk::TextBuffer,
    key: gdk::Key,
    mods: gdk::ModifierType,
    on_toggle: Rc<dyn Fn()>,
) -> bool {
    if mods.contains(gdk::ModifierType::CONTROL_MASK) || mods.contains(gdk::ModifierType::ALT_MASK) {
        return false;
    }
    let table = buffer.tag_table();
    if buffer.selection_bounds().is_some() {
        return false;
    }
    let caret = buffer.iter_at_mark(&buffer.get_insert());
    let line_idx = caret.line();
    let (start, end) = line_bounds(buffer, line_idx);

    if key == gdk::Key::Return || key == gdk::Key::KP_Enter {
        if start.child_anchor().is_some() {
            let mut content_start = start;
            content_start.forward_char();
            let rest = buffer.text(&content_start, &end, false);
            buffer.begin_user_action();
            if rest.trim().is_empty() && caret.line_offset() >= 1 {
                strip_line_formatting(buffer, line_idx);
            } else {
                let indent = read_indent(&start, &table);
                let star = has_tag_named(&start, &table, TAG_BULLET_STAR);
                let mut at = caret;
                buffer.insert(&mut at, "\n");
                let new_line = at.line();
                attach_checkbox(view, buffer, &mut at, false, star, on_toggle);
                if let Some(tag) = indent_tag_for(&indent) {
                    let (ns, ne) = line_bounds(buffer, new_line);
                    buffer.apply_tag_by_name(tag, &ns, &ne);
                }
            }
            buffer.end_user_action();
            return true;
        }
        let line_text = buffer.text(&start, &end, false).to_string();
        if line_text.starts_with("• ") && has_tag_named(&start, &table, TAG_BULLET) {
            buffer.begin_user_action();
            if line_text["• ".len()..].trim().is_empty() && caret.line_offset() >= 2 {
                strip_line_formatting(buffer, line_idx);
            } else {
                let indent = read_indent(&start, &table);
                let star = has_tag_named(&start, &table, TAG_BULLET_STAR);
                let mut at = caret;
                buffer.insert(&mut at, "\n");
                let off = at.offset();
                buffer.insert(&mut at, "• ");
                let a = buffer.iter_at_offset(off);
                let b = buffer.iter_at_offset(off + 2);
                buffer.apply_tag_by_name(TAG_BULLET, &a, &b);
                if star {
                    buffer.apply_tag_by_name(TAG_BULLET_STAR, &a, &b);
                }
                if let Some(tag) = indent_tag_for(&indent) {
                    let (ns, ne) = line_bounds(buffer, a.line());
                    buffer.apply_tag_by_name(tag, &ns, &ne);
                }
            }
            buffer.end_user_action();
            return true;
        }
        if has_tag_named(&start, &table, TAG_NUMBER) {
            if let Some((num_str, plen)) = parse_number_prefix(&line_text) {
                buffer.begin_user_action();
                let byte_after = line_text.char_indices().nth(plen).map(|(i, _)| i).unwrap_or(line_text.len());
                if line_text[byte_after..].trim().is_empty() && caret.line_offset() >= plen as i32 {
                    strip_line_formatting(buffer, line_idx);
                } else {
                    let indent = read_indent(&start, &table);
                    let next_num = num_str.parse::<u32>().unwrap_or(1) + 1;
                    let prefix = format!("{next_num}. ");
                    let prefix_chars = prefix.chars().count() as i32;
                    let mut at = caret;
                    buffer.insert(&mut at, "\n");
                    let off = at.offset();
                    buffer.insert(&mut at, &prefix);
                    let a = buffer.iter_at_offset(off);
                    let b = buffer.iter_at_offset(off + prefix_chars);
                    buffer.apply_tag_by_name(TAG_NUMBER, &a, &b);
                    if let Some(tag) = indent_tag_for(&indent) {
                        let (ns, ne) = line_bounds(buffer, a.line());
                        buffer.apply_tag_by_name(tag, &ns, &ne);
                    }
                }
                buffer.end_user_action();
                return true;
            }
        }
        if heading_level(&start, &end, &table).is_some() && caret == end {
            buffer.begin_user_action();
            let mut at = caret;
            buffer.insert(&mut at, "\n");
            let (ns, ne) = line_bounds(buffer, at.line());
            for tag in [TAG_H1, TAG_H2, TAG_H3] {
                buffer.remove_tag_by_name(tag, &ns, &ne);
            }
            buffer.end_user_action();
            return true;
        }
    }

    if key == gdk::Key::BackSpace {
        let plen = prefix_char_len(buffer, line_idx, &table) as i32;
        if plen > 0 && caret.line_offset() == plen {
            buffer.begin_user_action();
            strip_line_formatting(buffer, line_idx);
            buffer.end_user_action();
            return true;
        }
    }

    false
}

/// For `parse_inline` reuse by tests if needed.
#[allow(dead_code)]
fn _unused(_: fn(&str) -> Vec<Span>) {
    let _ = parse_inline("");
}
