//! Light Markdown styling in the editor. The text on disk is plain
//! Markdown and every character stays visible; marks are dimmed, the title
//! line and headings are larger, and `**bold**`, `*italic*`, `` `code` ``,
//! quotes, code blocks and done checklist items are drawn as such.

use gtk::prelude::*;
use gtk::{gdk, pango};

pub fn install_tags(buffer: &gtk::TextBuffer) {
    let table = buffer.tag_table();
    let add = |tag: gtk::TextTag| {
        table.add(&tag);
    };
    add(gtk::TextTag::builder().name("title").scale(1.6).weight(800).pixels_below_lines(6).build());
    add(gtk::TextTag::builder().name("h1").scale(1.4).weight(700).pixels_above_lines(8).build());
    add(gtk::TextTag::builder().name("h2").scale(1.2).weight(700).pixels_above_lines(6).build());
    add(gtk::TextTag::builder().name("h3").scale(1.05).weight(700).pixels_above_lines(4).build());
    add(gtk::TextTag::builder().name("mark").foreground_rgba(&gdk::RGBA::new(0.5, 0.5, 0.52, 1.0)).build());
    add(gtk::TextTag::builder().name("bold").weight(700).build());
    add(gtk::TextTag::builder().name("italic").style(pango::Style::Italic).build());
    add(gtk::TextTag::builder()
        .name("code")
        .family("monospace")
        .scale(0.92)
        .background_rgba(&gdk::RGBA::new(0.5, 0.5, 0.5, 0.16))
        .build());
    add(gtk::TextTag::builder().name("quote").style(pango::Style::Italic).foreground_rgba(&gdk::RGBA::new(0.6, 0.6, 0.62, 1.0)).build());
    add(gtk::TextTag::builder().name("done").strikethrough(true).foreground_rgba(&gdk::RGBA::new(0.5, 0.5, 0.52, 1.0)).build());
}

/// (tag, start char, end char) spans for a whole text.
pub fn spans(text: &str) -> Vec<(&'static str, usize, usize)> {
    let mut out = Vec::new();
    let mut offset = 0;
    let mut seen_title = false;
    let mut in_fence = false;
    for line in text.split('\n') {
        let len = line.chars().count();
        let trimmed = line.trim_start();
        let indent = len - trimmed.chars().count();
        if trimmed.starts_with("```") {
            out.push(("code", offset, offset + len));
            out.push(("mark", offset, offset + len));
            in_fence = !in_fence;
        } else if in_fence {
            out.push(("code", offset, offset + len));
        } else if !trimmed.is_empty() {
            let hashes = trimmed.chars().take_while(|c| *c == '#').count();
            let heading = hashes > 0 && hashes <= 6 && trimmed.chars().nth(hashes).is_none_or(|c| c == ' ');
            if !seen_title {
                seen_title = true;
                out.push(("title", offset, offset + len));
            } else if heading {
                out.push((["h1", "h2", "h3"][hashes.min(3) - 1], offset, offset + len));
            }
            if heading {
                out.push(("mark", offset + indent, offset + indent + hashes));
            }
            let marker = ["- [ ] ", "- [x] ", "- [X] ", "- ", "* ", "> "].into_iter().find(|m| trimmed.starts_with(m));
            if let Some(m) = marker {
                out.push(("mark", offset + indent, offset + indent + m.chars().count()));
                if m.starts_with("- [x") || m.starts_with("- [X") {
                    out.push(("done", offset + indent + m.len(), offset + len));
                }
                if m == "> " {
                    out.push(("quote", offset + indent, offset + len));
                }
            } else if let Some(dot) = trimmed.find(". ").filter(|&i| i > 0 && trimmed[..i].chars().all(|c| c.is_ascii_digit())) {
                out.push(("mark", offset + indent, offset + indent + dot + 1));
            }
            inline(line, offset, &mut out);
        }
        offset += len + 1;
    }
    out
}

/// `**bold**`, `*italic*` and `` `code` `` inside one line.
fn inline(line: &str, offset: usize, out: &mut Vec<(&'static str, usize, usize)>) {
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let (delim, tag): (&[char], &str) = if chars[i] == '`' {
            (&['`'], "code")
        } else if chars[i] == '*' && chars.get(i + 1) == Some(&'*') {
            (&['*', '*'], "bold")
        } else if chars[i] == '*' && chars.get(i + 1).is_some_and(|c| !c.is_whitespace()) && (i == 0 || chars[i - 1] != '*') && !(i == 0 && chars.get(1) == Some(&' ')) {
            (&['*'], "italic")
        } else {
            i += 1;
            continue;
        };
        let n = delim.len();
        let close = (i + n + 1..=chars.len().saturating_sub(n)).find(|&j| chars[j..j + n] == *delim);
        match close {
            Some(j) => {
                out.push((tag, offset + i, offset + j + n));
                out.push(("mark", offset + i, offset + i + n));
                out.push(("mark", offset + j, offset + j + n));
                i = j + n;
            }
            None => i += n,
        }
    }
}

pub fn apply(buffer: &gtk::TextBuffer) {
    let (start, end) = buffer.bounds();
    buffer.remove_all_tags(&start, &end);
    let text = buffer.text(&start, &end, false);
    for (tag, a, b) in spans(&text) {
        buffer.apply_tag_by_name(tag, &buffer.iter_at_offset(a as i32), &buffer.iter_at_offset(b as i32));
    }
}

#[cfg(test)]
mod tests {
    use super::spans;

    fn tags(text: &str) -> Vec<(&'static str, String)> {
        let chars: Vec<char> = text.chars().collect();
        spans(text).into_iter().map(|(t, a, b)| (t, chars[a..b].iter().collect())).collect()
    }

    #[test]
    fn title_headings_lists_and_inline() {
        let t = tags("# Trip\n## Pack\n- [x] Book *camp*\nSome **bold** and `code`\n> quote");
        assert!(t.contains(&("title", "# Trip".into())));
        assert!(t.contains(&("h2", "## Pack".into())));
        assert!(t.contains(&("done", "Book *camp*".into())));
        assert!(t.contains(&("italic", "*camp*".into())));
        assert!(t.contains(&("bold", "**bold**".into())));
        assert!(t.contains(&("code", "`code`".into())));
        assert!(t.contains(&("quote", "> quote".into())));
    }

    #[test]
    fn unicode_offsets_are_in_characters() {
        let t = tags("Café ☕\nPrix **10 €** ok");
        assert!(t.contains(&("bold", "**10 €**".into())));
    }

    #[test]
    fn a_lone_star_is_not_italic() {
        assert!(!tags("Title\n* item and 2 * 3").iter().any(|(t, _)| *t == "italic"));
    }
}
