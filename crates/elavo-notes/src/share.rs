//! Sharing a note: LocalSend through Elavo Files, an email, or a file
//! (Markdown, plain text, PDF). The pieces that don't need a display are
//! plain functions, so they have unit tests.

use std::path::{Path, PathBuf};

use gtk::prelude::*;
use gtk::{gio, glib};

/// Most of a note an email body carries; mailto: links have a size limit.
const MAIL_BODY_LIMIT: usize = 3500;

/// The kinds Export can write, by file extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Markdown,
    Text,
    Pdf,
}

impl Format {
    pub fn from_path(path: &Path) -> Format {
        match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
            Some("txt") => Format::Text,
            Some("pdf") => Format::Pdf,
            _ => Format::Markdown,
        }
    }
}

/// A file name for a note title: no path separators, never empty.
pub fn file_stem(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { ' ' } else { c })
        .collect();
    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let cleaned: String = cleaned.trim_matches('.').chars().take(80).collect();
    if cleaned.is_empty() {
        "Note".to_string()
    } else {
        cleaned
    }
}

/// The note as plain text: no heading marks or bold marks, real checkboxes.
pub fn plain_text(markdown: &str) -> String {
    let mut out = Vec::new();
    for line in markdown.lines() {
        let indent: String = line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
        let rest = line[indent.len()..].to_string();
        let rest = if rest.starts_with('#') { rest.trim_start_matches('#').trim_start().to_string() } else { rest };
        let rest = if let Some(item) = rest.strip_prefix("- [ ] ") {
            format!("\u{2610} {item}")
        } else if let Some(item) = rest.strip_prefix("- [x] ").or_else(|| rest.strip_prefix("- [X] ")) {
            format!("\u{2611} {item}")
        } else {
            rest
        };
        out.push(format!("{indent}{}", rest.replace("**", "").replace("__", "")));
    }
    let mut text = out.join("\n");
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text
}

/// A `mailto:` link that starts a message with the note as its body.
pub fn mailto_uri(title: &str, markdown: &str) -> String {
    let mut body = plain_text(markdown);
    if body.chars().count() > MAIL_BODY_LIMIT {
        body = body.chars().take(MAIL_BODY_LIMIT).collect::<String>();
        body.push_str("\n…\n");
    }
    let body = body.replace('\n', "\r\n");
    let esc = |s: &str| glib::Uri::escape_string(s, None, true).to_string();
    format!("mailto:?subject={}&body={}", esc(title), esc(&body))
}

/// Write the open note to `path` in the format its extension names.
pub fn export(path: &Path, title: &str, markdown: &str, parent: Option<&gtk::Window>) -> Result<(), String> {
    match Format::from_path(path) {
        Format::Markdown => std::fs::write(path, markdown).map_err(|e| e.to_string()),
        Format::Text => std::fs::write(path, plain_text(markdown)).map_err(|e| e.to_string()),
        Format::Pdf => export_pdf(path, title, markdown, parent),
    }
}

/// Where a note is staged before sending: a private folder in the runtime
/// directory, so nothing is left in the notes folder.
pub fn stage(title: &str, markdown: &str) -> Result<PathBuf, String> {
    let base = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let dir = base.join("elavo-notes-share");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{}.md", file_stem(title)));
    std::fs::write(&path, markdown).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Send `file` with LocalSend, through Elavo Files, which owns LocalSend
/// (its service, the nearby devices and the device picker). Notes asks
/// Files over D-Bus: `io.elavo.Files` action `localsend-send` takes the
/// file URIs and opens Files' own "Send with LocalSend" window. `done`
/// gets an error when Files can't do it.
pub fn send_with_localsend(file: &Path, done: impl FnOnce(Result<(), String>) + 'static) {
    let uri = gio::File::for_path(file).uri().to_string();
    let connection = match gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) {
        Ok(c) => c,
        Err(e) => return done(Err(format!("No session bus: {e}"))),
    };
    let proxy_connection = connection.clone();
    connection.call(
        Some("io.elavo.Files"),
        "/io/elavo/Files",
        "org.gtk.Actions",
        "List",
        None,
        None,
        gio::DBusCallFlags::NONE,
        10_000,
        gio::Cancellable::NONE,
        move |reply| {
            let actions = reply.ok().and_then(|v| v.child_value(0).get::<Vec<String>>()).unwrap_or_default();
            if !actions.iter().any(|a| a == "localsend-send") {
                return done(Err("Elavo Files can't receive a note to send yet. Update Files, or export the note and use Send with LocalSend… there.".to_string()));
            }
            let parameter = glib::Variant::tuple_from_iter([
                "localsend-send".to_variant(),
                vec![uri.to_variant()].to_variant(),
                glib::VariantDict::new(None).end(),
            ]);
            proxy_connection.call(
                Some("io.elavo.Files"),
                "/io/elavo/Files",
                "org.gtk.Actions",
                "Activate",
                Some(&parameter),
                None,
                gio::DBusCallFlags::NONE,
                10_000,
                gio::Cancellable::NONE,
                move |reply| done(reply.map(|_| ()).map_err(|e| e.to_string())),
            );
        },
    );
}

// PDF: GTK's print operation in export mode writes the file. The text is
// wrapped and paged here with cairo's own text API.

const MARGIN: f64 = 56.0;

#[derive(Clone, Copy, PartialEq)]
enum Style {
    Title,
    Heading,
    Body,
}

impl Style {
    fn size(self) -> f64 {
        match self {
            Style::Title => 22.0,
            Style::Heading => 15.0,
            Style::Body => 11.0,
        }
    }
    fn bold(self) -> bool {
        self != Style::Body
    }
    fn leading(self) -> f64 {
        self.size() * 1.4
    }
}

fn set_font(cr: &gtk::cairo::Context, style: Style) {
    let weight = if style.bold() { gtk::cairo::FontWeight::Bold } else { gtk::cairo::FontWeight::Normal };
    cr.select_font_face("Sans", gtk::cairo::FontSlant::Normal, weight);
    cr.set_font_size(style.size());
}

/// Break `markdown` into drawable lines no wider than `width`.
fn wrap(markdown: &str, width: f64) -> Vec<(String, Style)> {
    let surface = gtk::cairo::ImageSurface::create(gtk::cairo::Format::ARgb32, 1, 1).expect("cairo surface");
    let cr = gtk::cairo::Context::new(&surface).expect("cairo context");
    let mut lines = Vec::new();
    let mut first = true;
    for raw in plain_text(markdown).lines() {
        let marked = markdown.lines().find(|m| m.trim_start_matches('#').trim() == raw.trim()).is_some_and(|m| m.starts_with('#'));
        let style = if first && !raw.trim().is_empty() {
            Style::Title
        } else if marked {
            Style::Heading
        } else {
            Style::Body
        };
        if !raw.trim().is_empty() {
            first = false;
        }
        set_font(&cr, style);
        let indent_chars = raw.chars().take_while(|c| *c == ' ').count();
        let indent = " ".repeat(indent_chars);
        let mut current = String::new();
        for word in raw.trim_start().split(' ') {
            let candidate = if current.is_empty() { format!("{indent}{word}") } else { format!("{current} {word}") };
            let fits = cr.text_extents(&candidate).map(|e| e.x_advance() <= width).unwrap_or(true);
            if fits || current.is_empty() {
                current = candidate;
            } else {
                lines.push((std::mem::take(&mut current), style));
                current = format!("{indent}{word}");
            }
        }
        lines.push((current, style));
    }
    lines
}

type Pages = std::rc::Rc<std::cell::RefCell<Vec<Vec<(String, Style)>>>>;

fn export_pdf(path: &Path, title: &str, markdown: &str, parent: Option<&gtk::Window>) -> Result<(), String> {
    use std::cell::RefCell;
    use std::rc::Rc;

    let pages: Pages = Rc::new(RefCell::new(Vec::new()));
    let op = gtk::PrintOperation::new();
    op.set_export_filename(path);
    op.set_job_name(title);
    op.set_unit(gtk::Unit::Points);
    op.set_embed_page_setup(true);
    let setup = gtk::PageSetup::new();
    setup.set_paper_size(&gtk::PaperSize::new(Some(gtk::PAPER_NAME_LETTER)));
    op.set_default_page_setup(Some(&setup));
    let stored = pages.clone();
    let text = markdown.to_string();
    op.connect_begin_print(move |op, ctx| {
        let width = ctx.width() - 2.0 * MARGIN;
        let height = ctx.height() - 2.0 * MARGIN;
        let mut all: Vec<Vec<(String, Style)>> = vec![Vec::new()];
        let mut used = 0.0;
        for (line, style) in wrap(&text, width) {
            if used + style.leading() > height && !all.last().is_some_and(Vec::is_empty) {
                all.push(Vec::new());
                used = 0.0;
            }
            used += style.leading();
            all.last_mut().unwrap().push((line, style));
        }
        op.set_n_pages(all.len() as i32);
        *stored.borrow_mut() = all;
    });
    let drawn = pages.clone();
    op.connect_draw_page(move |_, ctx, number| {
        let cr = ctx.cairo_context();
        cr.set_source_rgb(0.0, 0.0, 0.0);
        let mut y = MARGIN;
        if let Some(page) = drawn.borrow().get(number as usize) {
            for (line, style) in page {
                set_font(&cr, *style);
                y += style.leading();
                cr.move_to(MARGIN, y - style.size() * 0.3);
                let _ = cr.show_text(line);
            }
        }
    });
    match op.run(gtk::PrintOperationAction::Export, parent) {
        Ok(gtk::PrintOperationResult::Error) => Err("The PDF couldn't be written.".to_string()),
        Ok(_) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_stems_are_safe() {
        assert_eq!(file_stem("A/B: C"), "A B C");
        assert_eq!(file_stem("  ..  "), "Note");
        assert_eq!(file_stem("Shopping list"), "Shopping list");
    }

    #[test]
    fn plain_text_drops_marks() {
        let text = plain_text("# Title\n\n**Bold** line\n- [ ] one\n- [x] two\n  - nested\n");
        assert_eq!(text, "Title\n\nBold line\n\u{2610} one\n\u{2611} two\n  - nested\n");
    }

    #[test]
    fn formats_follow_the_extension() {
        assert_eq!(Format::from_path(Path::new("a.txt")), Format::Text);
        assert_eq!(Format::from_path(Path::new("a.PDF")), Format::Pdf);
        assert_eq!(Format::from_path(Path::new("a.md")), Format::Markdown);
        assert_eq!(Format::from_path(Path::new("a")), Format::Markdown);
    }

    #[test]
    fn mailto_has_subject_and_body() {
        let uri = mailto_uri("Hi there", "# Hi there\nbody & more");
        assert!(uri.starts_with("mailto:?subject=Hi%20there&body=Hi%20there%0D%0Abody%20%26%20more"), "{uri}");
    }

    #[test]
    fn long_notes_are_cut_for_mailto() {
        let uri = mailto_uri("t", &"word ".repeat(2000));
        assert!(uri.len() < 12_000);
    }

    /// Needs a display (GTK's print operation): run only in a nested compositor.
    #[test]
    #[ignore = "needs a nested Wayland display"]
    fn exports_all_three_formats() {
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("elavo-notes-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let note = format!("# Trip\n\n## Packing\n- [ ] passport\n- [x] charger\n{}", "A long paragraph of words. ".repeat(400));
        for name in ["n.md", "n.txt", "n.pdf"] {
            let path = dir.join(name);
            export(&path, "Trip", &note, None).unwrap();
            assert!(std::fs::metadata(&path).unwrap().len() > 100, "{name} is empty");
        }
        assert_eq!(std::fs::read_to_string(dir.join("n.md")).unwrap(), note);
        assert!(std::fs::read_to_string(dir.join("n.txt")).unwrap().contains("\u{2611} charger"));
        let pdf = std::fs::read(dir.join("n.pdf")).unwrap();
        assert!(pdf.starts_with(b"%PDF"));
        assert!(pdf.len() > 1500, "a long note should make a multi-page PDF");
        if std::env::var_os("KEEP_EXPORTS").is_none() {
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }
}
