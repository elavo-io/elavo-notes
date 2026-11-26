//! Lossless conversion between plain Markdown notes and a rich-text line
//! representation (headings H1–H3, task checkboxes, bulleted and numbered
//! lists, **bold**, *italic*). Unsupported Markdown blocks and inline
//! constructs are preserved verbatim so nothing is ever lost on save.

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LineKind {
    Paragraph,
    /// Heading levels 1, 2, or 3.
    Heading(u8),
    /// `- item` or `* item` (preserves indentation and original bullet marker).
    Bullet { indent: String, marker: char },
    /// `1. item`, `2. item`, etc. (preserves indentation and number).
    Number { indent: String, number: String },
    /// `- [ ] item` or `- [x] item` (preserves indentation, bullet and check char).
    Task { indent: String, marker: char, checked: bool, check_char: char },
    /// Unsupported block line (fenced code, blockquote, horizontal rule,
    /// H4–H6, table, HTML block, link definition, indented code), kept verbatim.
    Raw,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    /// Verbatim inline Markdown (`` `code` ``, `[text](url)`, `\*`, etc.)
    /// that stays literal in rich mode and is emitted untouched on save.
    pub raw: bool,
}

impl Span {
    pub fn plain(text: impl Into<String>) -> Self {
        Span { text: text.into(), bold: false, italic: false, raw: false }
    }

    pub fn raw(text: impl Into<String>) -> Self {
        Span { text: text.into(), bold: false, italic: false, raw: true }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RichLine {
    pub kind: LineKind,
    pub spans: Vec<Span>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RichDoc {
    pub lines: Vec<RichLine>,
}

impl RichDoc {
    pub fn parse(markdown: &str) -> RichDoc {
        let mut lines = Vec::new();
        let mut fence: Option<(char, usize)> = None;

        for raw_line in markdown.split('\n') {
            let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
            if let Some((f_char, f_len)) = fence {
                lines.push(RichLine { kind: LineKind::Raw, spans: vec![Span::raw(line)] });
                if is_closing_fence(line, f_char, f_len) {
                    fence = None;
                }
                continue;
            }

            if let Some((f_char, f_len)) = opening_fence(line) {
                fence = Some((f_char, f_len));
                lines.push(RichLine { kind: LineKind::Raw, spans: vec![Span::raw(line)] });
                continue;
            }

            lines.push(parse_line(line));
        }

        RichDoc { lines }
    }

    pub fn serialize(&self) -> String {
        let mut out = Vec::with_capacity(self.lines.len());
        for line in &self.lines {
            out.push(serialize_line(line));
        }
        out.join("\n")
    }
}

fn opening_fence(line: &str) -> Option<(char, usize)> {
    let trimmed = line.trim_start_matches(' ');
    let lead = line.len() - trimmed.len();
    if lead > 3 {
        return None;
    }
    let ch = trimmed.chars().next()?;
    if ch != '`' && ch != '~' {
        return None;
    }
    let count = trimmed.chars().take_while(|c| *c == ch).count();
    if count < 3 {
        return None;
    }
    let rest = &trimmed[count..];
    // Backtick fences cannot contain backticks in the info string.
    if ch == '`' && rest.contains('`') {
        return None;
    }
    Some((ch, count))
}

fn is_closing_fence(line: &str, ch: char, min_len: usize) -> bool {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return false;
    }
    let count = trimmed.chars().take_while(|c| *c == ch).count();
    count >= min_len && trimmed[count..].trim().is_empty()
}

fn is_thematic_break(line: &str) -> bool {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return false;
    }
    let Some(ch) = trimmed.chars().next().filter(|c| matches!(c, '-' | '*' | '_')) else {
        return false;
    };
    let mut count = 0;
    for c in trimmed.chars() {
        if c == ch {
            count += 1;
        } else if c != ' ' && c != '\t' {
            return false;
        }
    }
    count >= 3
}

fn is_link_ref_def(line: &str) -> bool {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 || !trimmed.starts_with('[') {
        return false;
    }
    let Some(close) = trimmed[1..].find("]:") else {
        return false;
    };
    !trimmed[1..1 + close].trim().is_empty() && !trimmed[1 + close + 2..].trim().is_empty()
}

fn is_html_line(line: &str) -> bool {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return false;
    }
    if trimmed.starts_with("<!--") {
        return true;
    }
    if let Some(after) = trimmed.strip_prefix('<') {
        let name = after.strip_prefix('/').unwrap_or(after);
        return name.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && after.contains('>')
            && !after.starts_with("http://")
            && !after.starts_with("https://");
    }
    false
}

fn is_setext_underline(line: &str) -> bool {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return false;
    }
    let t = trimmed.trim_end();
    !t.is_empty() && (t.chars().all(|c| c == '=') || (t.len() >= 2 && t.chars().all(|c| c == '-')))
}

fn parse_task(line: &str) -> Option<RichLine> {
    let indent_len = line.len() - line.trim_start_matches([' ', '\t']).len();
    let indent = line[..indent_len].to_string();
    let rest = &line[indent_len..];
    let marker = rest.chars().next().filter(|c| *c == '-' || *c == '*')?;
    let after_marker = rest[1..].strip_prefix(' ')?;
    let check_char = after_marker.strip_prefix('[')?.chars().next().filter(|c| matches!(c, ' ' | 'x' | 'X'))?;
    let after_bracket = &after_marker[2..];
    let body = if let Some(after_close) = after_bracket.strip_prefix("] ") {
        after_close
    } else if after_bracket == "]" {
        ""
    } else {
        return None;
    };
    Some(RichLine {
        kind: LineKind::Task { indent, marker, checked: check_char != ' ', check_char },
        spans: parse_inline(body),
    })
}

fn parse_bullet(line: &str) -> Option<RichLine> {
    let indent_len = line.len() - line.trim_start_matches([' ', '\t']).len();
    let indent = line[..indent_len].to_string();
    let rest = &line[indent_len..];
    let marker = rest.chars().next().filter(|c| *c == '-' || *c == '*')?;
    let body = rest[1..].strip_prefix(' ')?;
    Some(RichLine { kind: LineKind::Bullet { indent, marker }, spans: parse_inline(body) })
}

fn parse_number(line: &str) -> Option<RichLine> {
    let indent_len = line.len() - line.trim_start_matches([' ', '\t']).len();
    let indent = line[..indent_len].to_string();
    let rest = &line[indent_len..];
    let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 || digits > 9 {
        return None;
    }
    let number = rest[..digits].to_string();
    let body = rest[digits..].strip_prefix(". ")?;
    Some(RichLine { kind: LineKind::Number { indent, number }, spans: parse_inline(body) })
}

fn parse_heading(line: &str) -> Option<RichLine> {
    if line.starts_with(' ') || line.starts_with('\t') {
        return None;
    }
    let hashes = line.chars().take_while(|c| *c == '#').count();
    if !(1..=3).contains(&hashes) {
        return None;
    }
    let rest = &line[hashes..];
    let body = if rest.is_empty() { "" } else { rest.strip_prefix(' ')? };
    Some(RichLine { kind: LineKind::Heading(hashes as u8), spans: parse_inline(body) })
}

fn is_unsupported_block(line: &str) -> bool {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() <= 3 && trimmed.starts_with('>') {
        return true;
    }
    if is_thematic_break(line) || is_setext_underline(line) || is_link_ref_def(line) || is_html_line(line) {
        return true;
    }
    if trimmed.starts_with('|') {
        return true;
    }
    // H4–H6 (and indented H1–H3 with 1..=3 leading spaces) kept verbatim.
    let hashes = trimmed.chars().take_while(|c| *c == '#').count();
    if hashes >= 4 && (trimmed.len() == hashes || trimmed[hashes..].starts_with(' ')) {
        return true;
    }
    if line.starts_with(' ') && (1..=3).contains(&(line.len() - trimmed.len())) && (1..=3).contains(&hashes) {
        return true;
    }
    false
}

fn parse_line(line: &str) -> RichLine {
    if is_thematic_break(line) {
        return RichLine { kind: LineKind::Raw, spans: vec![Span::raw(line)] };
    }
    if let Some(task) = parse_task(line) {
        return task;
    }
    if let Some(bullet) = parse_bullet(line) {
        return bullet;
    }
    if let Some(number) = parse_number(line) {
        return number;
    }
    if is_unsupported_block(line) || line.starts_with("    ") || line.starts_with('\t') {
        return RichLine { kind: LineKind::Raw, spans: vec![Span::raw(line)] };
    }
    if let Some(heading) = parse_heading(line) {
        return heading;
    }
    RichLine { kind: LineKind::Paragraph, spans: parse_inline(line) }
}

/// Parse inline `**bold**`, `*italic*`, `***both***` while keeping
/// `` `code` ``, `[links](url)`, `![img](url)`, `\*escapes\*`, etc. as raw.
pub fn parse_inline(text: &str) -> Vec<Span> {
    let mut out = Vec::new();
    parse_inline_into(text, false, false, &mut out);
    merge_spans(out)
}

fn push_span(out: &mut Vec<Span>, text: &str, bold: bool, italic: bool, raw: bool) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut() {
        if last.bold == bold && last.italic == italic && last.raw == raw {
            last.text.push_str(text);
            return;
        }
    }
    out.push(Span { text: text.to_string(), bold, italic, raw });
}

fn merge_spans(spans: Vec<Span>) -> Vec<Span> {
    let mut out = Vec::with_capacity(spans.len());
    for s in spans {
        push_span(&mut out, &s.text, s.bold, s.italic, s.raw);
    }
    out
}

/// Byte offset after an opaque inline token (`\x`, `` `code` ``, `[a](b)`, `![a](b)`).
fn opaque_token_end(bytes: &[u8], i: usize) -> Option<usize> {
    if bytes[i] == b'\\' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_punctuation() {
        return Some(i + 2);
    }
    if bytes[i] == b'`' {
        let ticks = bytes[i..].iter().take_while(|b| **b == b'`').count();
        let mut j = i + ticks;
        while j < bytes.len() {
            if bytes[j] == b'`' {
                let run = bytes[j..].iter().take_while(|b| **b == b'`').count();
                if run == ticks {
                    return Some(j + run);
                }
                j += run;
            } else {
                j += 1;
            }
        }
        return None;
    }
    let bracket_start = if bytes[i] == b'!' && i + 1 < bytes.len() && bytes[i + 1] == b'[' {
        i + 1
    } else if bytes[i] == b'[' {
        i
    } else {
        return None;
    };
    let mut j = bracket_start + 1;
    let mut depth = 1usize;
    while j < bytes.len() && depth > 0 {
        if bytes[j] == b'\\' && j + 1 < bytes.len() {
            j += 2;
            continue;
        }
        if bytes[j] == b'[' {
            depth += 1;
        } else if bytes[j] == b']' {
            depth -= 1;
        }
        j += 1;
    }
    if depth != 0 || j >= bytes.len() || bytes[j] != b'(' {
        return None;
    }
    j += 1;
    let mut p_depth = 1usize;
    while j < bytes.len() && p_depth > 0 {
        if bytes[j] == b'\\' && j + 1 < bytes.len() {
            j += 2;
            continue;
        }
        if bytes[j] == b'(' {
            p_depth += 1;
        } else if bytes[j] == b')' {
            p_depth -= 1;
        }
        j += 1;
    }
    (p_depth == 0).then_some(j)
}

fn next_char_not_ws(text: &str, byte_idx: usize) -> bool {
    text[byte_idx..].chars().next().is_some_and(|c| !c.is_whitespace())
}

fn prev_char_not_ws(text: &str, byte_idx: usize) -> bool {
    text[..byte_idx].chars().next_back().is_some_and(|c| !c.is_whitespace())
}

/// Find the closing delimiter of `len` stars starting from `from`, skipping
/// opaque tokens (`\x`, `` `...` ``, `[...](...)`) and honoring inner runs.
fn find_closing_stars(text: &str, from: usize, len: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        if let Some(end) = opaque_token_end(bytes, i) {
            i = end;
            continue;
        }
        if bytes[i] == b'*' {
            let run = bytes[i..].iter().take_while(|b| **b == b'*').count();
            if run == len && i > from && prev_char_not_ws(text, i) {
                return Some(i);
            }
            if len == 1 && run >= 2 {
                // Could be nested **bold** inside *italic*, or *** closing.
                if run == 2 && next_char_not_ws(text, i + 2) {
                    if let Some(inner_close) = find_closing_stars(text, i + 2, 2) {
                        i = inner_close + 2;
                        continue;
                    }
                }
                if run == 3 && i > from && prev_char_not_ws(text, i) {
                    return Some(i + 2);
                }
            }
            if len == 2 && run == 3 && i > from && prev_char_not_ws(text, i) {
                return Some(i + 1);
            }
            i += run;
        } else {
            i += 1;
        }
    }
    None
}

fn parse_inline_into(text: &str, bold: bool, italic: bool, out: &mut Vec<Span>) {
    let bytes = text.as_bytes();
    let mut i = 0;
    let mut plain_start = 0;

    while i < bytes.len() {
        if let Some(end) = opaque_token_end(bytes, i) {
            push_span(out, &text[plain_start..i], bold, italic, false);
            push_span(out, &text[i..end], bold, italic, true);
            i = end;
            plain_start = end;
            continue;
        }
        if bytes[i] == b'*' {
            let run = bytes[i..].iter().take_while(|b| **b == b'*').count();
            if run == 3 && !bold && !italic && next_char_not_ws(text, i + 3) {
                if let Some(close) = find_closing_stars(text, i + 3, 3) {
                    push_span(out, &text[plain_start..i], bold, italic, false);
                    parse_inline_into(&text[i + 3..close], true, true, out);
                    i = close + 3;
                    plain_start = i;
                    continue;
                }
            }
            if run >= 2 && !bold && next_char_not_ws(text, i + 2) {
                if let Some(close) = find_closing_stars(text, i + 2, 2) {
                    push_span(out, &text[plain_start..i], bold, italic, false);
                    parse_inline_into(&text[i + 2..close], true, italic, out);
                    i = close + 2;
                    plain_start = i;
                    continue;
                }
            }
            if run == 1 && !italic && next_char_not_ws(text, i + 1) {
                if let Some(close) = find_closing_stars(text, i + 1, 1) {
                    push_span(out, &text[plain_start..i], bold, italic, false);
                    parse_inline_into(&text[i + 1..close], bold, true, out);
                    i = close + 1;
                    plain_start = i;
                    continue;
                }
            }
            i += run;
        } else {
            i += 1;
        }
    }
    push_span(out, &text[plain_start..], bold, italic, false);
}

fn serialize_line(line: &RichLine) -> String {
    match &line.kind {
        LineKind::Raw => line.spans.iter().map(|s| s.text.as_str()).collect(),
        LineKind::Paragraph => serialize_spans(&line.spans),
        LineKind::Heading(level) => format!("{} {}", "#".repeat((*level).clamp(1, 3) as usize), serialize_spans(&line.spans)),
        LineKind::Bullet { indent, marker } => format!("{indent}{marker} {}", serialize_spans(&line.spans)),
        LineKind::Number { indent, number } => format!("{indent}{number}. {}", serialize_spans(&line.spans)),
        LineKind::Task { indent, marker, checked, check_char } => {
            let mark = if *checked { if *check_char == 'X' { 'X' } else { 'x' } } else { ' ' };
            format!("{indent}{marker} [{mark}] {}", serialize_spans(&line.spans))
        }
    }
}

/// Serialize spans back to inline Markdown, keeping raw spans verbatim and
/// nesting `**bold**` / `*italic*` cleanly without invalid `** **`.
pub fn serialize_spans(spans: &[Span]) -> String {
    // Normalize runs: outer whitespace of a formatted span should sit outside
    // the `*` / `**` markers, and raw spans are always unstyled wrappers.
    let mut normalized: Vec<Span> = Vec::with_capacity(spans.len());
    // Merge adjacent raw/plain/styled spans first so boundary checks are exact.
    let mut merged: Vec<Span> = Vec::with_capacity(spans.len());
    for span in spans {
        if !span.text.is_empty() {
            push_span(&mut merged, &span.text, !span.raw && span.bold, !span.raw && span.italic, span.raw);
        }
    }
    for (idx, span) in merged.iter().enumerate() {
        if span.raw || (!span.bold && !span.italic) {
            push_span(&mut normalized, &span.text, false, false, span.raw);
            continue;
        }
        let prev = idx.checked_sub(1).and_then(|i| merged.get(i));
        let next = merged.get(idx + 1);
        let shares_prev = prev.is_some_and(|p| !p.raw && ((span.bold && p.bold) || (span.italic && p.italic)));
        let shares_next = next.is_some_and(|n| !n.raw && ((span.bold && n.bold) || (span.italic && n.italic)));
        if span.text.trim().is_empty() && !shares_prev && !shares_next {
            push_span(&mut normalized, &span.text, false, false, false);
            continue;
        }
        let lead_len = if shares_prev { 0 } else { span.text.len() - span.text.trim_start().len() };
        let trail_len = if shares_next { span.text.len() } else { span.text.trim_end().len() };
        if lead_len >= trail_len {
            push_span(&mut normalized, &span.text, false, false, false);
            continue;
        }
        push_span(&mut normalized, &span.text[..lead_len], false, false, false);
        push_span(&mut normalized, &span.text[lead_len..trail_len], span.bold, span.italic, false);
        push_span(&mut normalized, &span.text[trail_len..], false, false, false);
    }

    let mut out = String::new();
    let mut open: Vec<&'static str> = Vec::new();

    for (idx, span) in normalized.iter().enumerate() {
        let target_bold = !span.raw && span.bold;
        let target_italic = !span.raw && span.italic;

        // Close any active markers that shouldn't continue, in LIFO order.
        let keep_bold = target_bold;
        let keep_italic = target_italic;
        while let Some(&top) = open.last() {
            let close_top = (top == "**" && !keep_bold) || (top == "*" && !keep_italic);
            let close_outer = open.len() == 2 && ((open[0] == "**" && !keep_bold) || (open[0] == "*" && !keep_italic));
            if close_top || close_outer {
                out.push_str(open.pop().unwrap());
            } else {
                break;
            }
        }

        let has_bold = open.contains(&"**");
        let has_italic = open.contains(&"*");
        let need_bold = target_bold && !has_bold;
        let need_italic = target_italic && !has_italic;

        if need_bold && need_italic {
            // Check if the next run keeps bold (so `**` should be outer) or italic (`*` outer).
            let next = normalized.get(idx + 1);
            let bold_continues = next.is_some_and(|n| !n.raw && n.bold && !n.italic);
            let italic_continues = next.is_some_and(|n| !n.raw && !n.bold && n.italic);
            if italic_continues && !bold_continues {
                out.push('*');
                out.push_str("**");
                open.push("*");
                open.push("**");
            } else {
                out.push_str("**");
                out.push('*');
                open.push("**");
                open.push("*");
            }
        } else if need_bold {
            out.push_str("**");
            open.push("**");
        } else if need_italic {
            out.push('*');
            open.push("*");
        }

        out.push_str(&span.text);
    }

    while let Some(marker) = open.pop() {
        out.push_str(marker);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(md: &str) -> String {
        RichDoc::parse(md).serialize()
    }

    #[test]
    fn roundtrips_supported_constructs_losslessly() {
        let doc = "\
# Trip to Big Sur

Leave Friday after lunch, back Sunday night.

## Pack
### Gear
- Layers and a rain shell
* Camera and the **wide** lens
  - Nested *microfiber* cloth
- [x] Book the campsite at Kirk Creek
- [ ] Fill the **cooler** with *ice*
  - [ ] Nested task

## Stops
1. Bixby Bridge at sunset
2. McWay Falls
3. Nepenthe for lunch
";
        let parsed = RichDoc::parse(doc);
        assert_eq!(parsed.lines[0].kind, LineKind::Heading(1));
        assert_eq!(parsed.lines[4].kind, LineKind::Heading(2));
        assert_eq!(parsed.lines[5].kind, LineKind::Heading(3));
        assert!(matches!(parsed.lines[9].kind, LineKind::Task { checked: true, .. }));
        assert!(matches!(parsed.lines[10].kind, LineKind::Task { checked: false, .. }));
        assert_eq!(parsed.serialize(), doc);
    }

    #[test]
    fn roundtrips_bold_italic_combinations() {
        let md = "**bold** and *italic* and ***both*** and **outer *inner* outer** and *it **is** nested*\n";
        assert_eq!(roundtrip(md), md);
    }

    #[test]
    fn preserves_unsupported_markdown_verbatim() {
        let doc = "\
# Mixed Note

> Blockquote with **stars** and # not a heading

#### Heading 4 stays raw
###### Heading 6 stays raw

---

```rust
// fenced code with # heading and - [ ] task and **bold**
fn main() { let x = 2 * 3; }
```

~~~
tilde fence
~~~

Inline `code with *stars* and **more**` and [link *text*](https://example.com/a*b) and ![img](a.png).
Escaped \\*stars\\* and ~~strike~~ and foo_bar_baz and 2 * 3 = 6 and **unclosed.

| Col A | Col B |
| ----- | ----- |
| 1     | 2     |

<!-- html comment -->
[ref]: https://example.com
    indented code block
";
        assert_eq!(roundtrip(doc), doc);
    }

    #[test]
    fn rich_spans_do_not_expose_markdown_stars_for_bold_and_italic() {
        let doc = RichDoc::parse("Hello **world** and *sky* plus `a * b`");
        let text: String = doc.lines[0].spans.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(text, "Hello world and sky plus `a * b`");
        assert!(doc.lines[0].spans[1].bold);
        assert!(doc.lines[0].spans[3].italic);
        assert!(doc.lines[0].spans[5].raw);
        assert_eq!(doc.serialize(), "Hello **world** and *sky* plus `a * b`");
    }

    #[test]
    fn serialize_trims_outer_spaces_from_styled_spans() {
        let spans = vec![
            Span::plain("say"),
            Span { text: " hello ".into(), bold: true, italic: false, raw: false },
            Span::plain("world"),
        ];
        assert_eq!(serialize_spans(&spans), "say **hello** world");
    }

    #[test]
    fn hashtags_and_empty_notes_roundtrip() {
        assert_eq!(roundtrip(""), "");
        assert_eq!(roundtrip("#hashtag in text"), "#hashtag in text");
        assert_eq!(roundtrip("Plain title\n\nBody without trailing newline"), "Plain title\n\nBody without trailing newline");
    }

    #[test]
    fn roundtrips_mixed_sample_note_and_checkbox_toggle() {
        let md = "# Trip to Big Sur\n\n## Packing\n- [x] **Two-person** tent\n- [ ] *Headlamp* + spare batteries\n* [X] Stove fuel\n\n## Route\n1. Highway 1 south\n2. Stop at **Bixby** Bridge\n\n- Morning coffee\n  - Oat milk\n\n> Coastal fog clears by noon.\n\n```sh\necho \"leave early\"\n```\n";
        assert_eq!(roundtrip(md), md);

        let mut doc = RichDoc::parse(md);
        if let LineKind::Task { checked, .. } = &mut doc.lines[4].kind {
            *checked = true;
        }
        let toggled = doc.serialize();
        assert!(toggled.contains("- [x] *Headlamp* + spare batteries"));
        assert!(toggled.contains("```sh\necho \"leave early\"\n```"));
    }

    #[test]
    fn roundtrips_inline_styles_inside_headings_and_lists_and_edge_cases() {
        let md = "## **Important** *Notes*\n- [ ] \n- item with `**literal**` code and [link](https://example.com) and \\*escaped\\*\nUnclosed *star stays literal\n";
        assert_eq!(roundtrip(md), md);
    }
}
