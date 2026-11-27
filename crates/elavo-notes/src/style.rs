//! The window's CSS and small helpers.

use gtk::prelude::*;
use gtk::{gdk, glib};

pub const CSS: &str = r#"
/* The windows set their own classes, which drops GTK's .background and the
   theme's text color with it; without this, text falls back to white. */
window.elavo-notes { background-color: @theme_base_color; color: @theme_fg_color; }

/* Title bar: 56px, with a 40px format pill and 7–8px above and below. */
window.elavo-notes headerbar { min-height: 56px; }
window.elavo-notes headerbar button,
window.elavo-notes headerbar menubutton,
window.elavo-notes headerbar entry {
  margin-top: 7px;
  margin-bottom: 7px;
}
window.elavo-notes headerbar menubutton > button {
  margin-top: 0;
  margin-bottom: 0;
}
.en-heading { font-weight: bold; font-size: 14px; }
.en-subheading { font-size: 11px; opacity: 0.55; }
.en-subheading.error { color: @error_color; opacity: 1; }

/* Round …, compose, trash, share, and the sidebar toggle: 40px, 20px icons. */
window.elavo-notes headerbar button.en-round,
window.elavo-notes headerbar button.en-sidebar-toggle,
window.elavo-notes headerbar menubutton.en-round > button {
  min-width: 40px;
  min-height: 40px;
  padding: 0;
  border: none;
  border-radius: 9999px;
  -gtk-icon-size: 20px;
  background-color: alpha(currentColor, 0.08);
  background-image: none;
  box-shadow: none;
}
window.elavo-notes headerbar button.en-round:hover,
window.elavo-notes headerbar button.en-sidebar-toggle:hover,
window.elavo-notes headerbar menubutton.en-round > button:hover {
  background-color: alpha(currentColor, 0.14);
}

/* The format pill: a 40px capsule, 20px icons, ~40px-wide buttons
   with 12px side padding and 14px between them. Flat fill, same
   as the round …, compose and trash buttons — no border, highlight,
   gradient or shadow. */
window.elavo-notes headerbar .en-pill {
  min-height: 40px;
  margin-top: 7px;
  margin-bottom: 7px;
  padding: 0 6px;
  border: none;
  border-radius: 9999px;
  background-color: alpha(currentColor, 0.08);
  background-image: none;
  box-shadow: none;
}
window.elavo-notes headerbar .en-pill button,
window.elavo-notes headerbar .en-pill menubutton,
window.elavo-notes headerbar .en-pill menubutton > button {
  margin: 0;
  min-height: 40px;
  min-width: 40px;
  padding: 0 12px;
  border: none;
  border-radius: 9999px;
  -gtk-icon-size: 20px;
  background-image: none;
  box-shadow: none;
}
window.elavo-notes headerbar .en-pill menubutton.en-aa > button {
  font-weight: 700;
  font-size: 15px;
  min-width: 40px;
  padding: 0 12px;
}
window.elavo-notes headerbar .en-pill button:checked {
  background-color: alpha(currentColor, 0.16);
}

/* Search field, same 40px height as the other title-bar controls. */
entry.search {
  min-height: 40px;
  padding: 0 12px;
  border-color: transparent;
  border-radius: 9999px;
  box-shadow: none;
}

/* The folders: a little darker than the list. */
.en-folders { background-color: shade(@theme_base_color, 0.95); border-right: 1px solid alpha(currentColor, 0.08); }
.en-folders list { background: transparent; }
.en-folder-heading { font-size: 12px; font-weight: bold; opacity: 0.5; margin: 12px 6px 4px 6px; }
.en-folder-list row { border-radius: 8px; margin: 1px 8px; padding: 6px 8px; }
.en-folder-list row.selectable:hover { background-color: alpha(currentColor, 0.06); }
.en-folder-list row:selected { background-color: #f3d98a; color: #241d06; }
.en-folder-name { font-size: 13px; }
.en-folder-count { font-size: 12px; opacity: 0.55; }
.en-folder-icon { color: #a87a00; }
.en-folder-list row:selected .en-folder-icon { color: #6e5000; }
.en-tag-icon { opacity: 0.6; }
.en-new-folder { margin: 6px 10px 10px 10px; opacity: 0.8; }

/* The note list. */
.en-sidebar { background-color: alpha(currentColor, 0.035); border-right: 1px solid alpha(currentColor, 0.08); }
.en-sidebar list { background: transparent; }
.en-notes row { border-radius: 8px; margin: 1px 8px; padding: 0 10px; min-height: 74px; }
.en-notes row.selectable:hover { background-color: alpha(currentColor, 0.05); }
.en-notes row:selected { background-color: #f3d98a; color: #241d06; }
.en-notes row:selected .en-date { opacity: 0.95; }
.en-notes row:selected .en-snippet { opacity: 0.8; }
.en-month { font-weight: bold; font-size: 15px; margin: 14px 18px 4px 18px; }
.en-row-folder { opacity: 0.55; }
.en-title { font-weight: bold; font-size: 13px; }
.en-date { font-size: 12px; opacity: 0.8; }
.en-snippet { font-size: 12px; opacity: 0.55; }
.en-placeholder { opacity: 0.5; margin: 24px 12px; }

/* The note. */
.en-editor-date { font-size: 12px; opacity: 0.5; margin-top: 14px; }
.en-editor { font-size: 15px; background: transparent; }
.en-editor text { background: transparent; }
.en-toolbar-sep { margin: 4px 4px; opacity: 0.45; }
.en-fmt-btn { min-width: 28px; min-height: 26px; padding: 2px 6px; font-size: 12px; font-weight: 700; border-radius: 6px; }
.en-mode-btn { min-height: 26px; padding: 2px 10px; font-size: 12px; font-weight: 600; border-radius: 6px; }

/* Checklist circles: an empty ring, or yellow with a dark check. */
checkbutton.en-check { margin-right: 7px; padding: 0; min-height: 0; min-width: 0; }
checkbutton.en-check check {
  min-width: 18px; min-height: 18px;
  border-radius: 9999px;
  border: 2px solid alpha(@theme_fg_color, 0.4);
  background-color: transparent;
  background-image: none;
  box-shadow: none;
  color: transparent;
  -gtk-icon-source: none;
}
checkbutton.en-check check:hover { border-color: alpha(@theme_fg_color, 0.65); }
checkbutton.en-check check:checked {
  background-color: #dcaa1c;
  border-color: #b8860b;
  color: #2a2208;
  -gtk-icon-source: -gtk-icontheme("object-select-symbolic");
}

.en-empty-title { font-size: 20px; font-weight: bold; }
.en-empty-body { opacity: 0.6; }
window.en-dialog-window { border: 1px solid alpha(currentColor, 0.16); background-color: shade(@theme_bg_color, 1.08); color: @theme_fg_color; }
.en-dialog { padding: 20px 22px 18px 22px; }
.en-dialog-title { font-size: 15px; font-weight: bold; }
.en-dialog-body { opacity: 0.7; }

/* Dark mode keeps the darker folders and the deep gold selection. The light
   values above are the defaults; this provider follows the color scheme
   (see load_css). */
@media (prefers-color-scheme: dark) {
  window.elavo-notes, window.en-dialog-window { color: #ffffff; }
  .en-folders { background-color: shade(@theme_base_color, 0.82); }
  .en-folder-list row:selected,
  .en-notes row:selected { background-color: #7d6420; color: #ffffff; }
  .en-folder-icon { color: #e8b82e; }
  .en-folder-list row:selected .en-folder-icon { color: #f4cf5c; }
  checkbutton.en-check check:checked { background-color: #e8b82e; border-color: #e8b82e; }
}
"#;

pub fn load_css() {
    let Some(display) = gdk::Display::default() else { return };
    let provider = gtk::CssProvider::new();
    // A provider the app adds evaluates prefers-color-scheme as light unless
    // told otherwise, so tie it to the scheme GTK uses for the theme.
    if let Some(settings) = gtk::Settings::default() {
        if settings.find_property("gtk-interface-color-scheme").is_some()
            && provider.find_property("prefers-color-scheme").is_some()
        {
            settings
                .bind_property(
                    "gtk-interface-color-scheme",
                    &provider,
                    "prefers-color-scheme",
                )
                .sync_create()
                .build();
        }
    }
    provider.load_from_string(CSS);
    gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
}

pub fn label(text: &str, classes: &[&str]) -> gtk::Label {
    gtk::Label::builder().label(text).xalign(0.0).css_classes(classes.to_vec()).build()
}

/// `9:41 AM` for today, else `5/29/26`, as the note list in macOS Notes shows it.
pub fn list_date(unix: i64) -> String {
    let (Ok(when), Ok(now)) = (glib::DateTime::from_unix_local(unix), glib::DateTime::now_local()) else {
        return String::new();
    };
    let format = |f: &str| when.format(f).map(|s| s.to_string()).unwrap_or_default();
    if (when.year(), when.day_of_year()) == (now.year(), now.day_of_year()) {
        format("%-I:%M %p")
    } else {
        format("%-m/%-d/%y")
    }
}

/// `November`, or `November 2025` for an earlier year: the list's section headings.
pub fn month_heading(unix: i64) -> String {
    let (Ok(when), Ok(now)) = (glib::DateTime::from_unix_local(unix), glib::DateTime::now_local()) else {
        return String::new();
    };
    let format = |f: &str| when.format(f).map(|s| s.to_string()).unwrap_or_default();
    if when.year() == now.year() {
        format("%B")
    } else {
        format("%B %Y")
    }
}

/// `November 25, 2026 at 9:41 AM`, above the note.
pub fn long_date(unix: i64) -> String {
    glib::DateTime::from_unix_local(unix)
        .ok()
        .and_then(|d| d.format("%B %-d, %Y at %-I:%M %p").ok())
        .map(|s| s.to_string())
        .unwrap_or_default()
}

/// A small modal dialog: a title, a body widget, Cancel and a confirm
/// button. `on_confirm` runs when the confirm button (or Enter) is used.
pub fn confirm_dialog(
    parent: &gtk::Window,
    title: &str,
    body: &gtk::Widget,
    confirm: &str,
    destructive: bool,
    on_confirm: impl Fn() + 'static,
) -> gtk::Window {
    let dialog = gtk::Window::builder().transient_for(parent).modal(true).title(title).resizable(false).default_width(380).css_classes(["en-dialog-window"]).build();
    dialog.set_decorated(false);
    let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).css_classes(["en-dialog"]).build();
    let heading = label(title, &["en-dialog-title"]);
    heading.set_wrap(true);
    content.append(&heading);
    content.append(body);
    let buttons = gtk::Box::builder().spacing(8).halign(gtk::Align::End).margin_top(6).build();
    let cancel = gtk::Button::with_label("Cancel");
    let ok = gtk::Button::builder().label(confirm).css_classes([if destructive { "destructive-action" } else { "suggested-action" }]).build();
    buttons.append(&cancel);
    buttons.append(&ok);
    content.append(&buttons);
    dialog.set_child(Some(&content));
    dialog.set_default_widget(Some(&ok));
    let d = dialog.clone();
    cancel.connect_clicked(move |_| d.close());
    let d = dialog.clone();
    ok.connect_clicked(move |_| {
        on_confirm();
        d.close();
    });
    let keys = gtk::EventControllerKey::new();
    let d = dialog.clone();
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gdk::Key::Escape {
            d.close();
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    dialog.add_controller(keys);
    dialog.present();
    if destructive {
        cancel.grab_focus();
    } else {
        ok.grab_focus();
    }
    dialog
}

/// Text tag colors for marks, quotes, done items, bullets and numbers, as
/// fractions of the editor's text color, so they read in light and dark.
const TEXT_TINTS: &[(&str, f32)] = &[
    ("mark", 0.46),
    ("quote", 0.59),
    ("done", 0.46),
    (crate::rich_editor::TAG_QUOTE, 0.59),
    (crate::rich_editor::TAG_DONE, 0.46),
    (crate::rich_editor::TAG_BULLET, 0.65),
    (crate::rich_editor::TAG_NUMBER, 0.65),
];

/// Recolor the dimmed text tags from the editor's current text color, now
/// and whenever the color scheme or theme changes.
pub fn follow_text_tints(view: &gtk::TextView) {
    let apply = {
        let view = view.downgrade();
        move || {
            let Some(view) = view.upgrade() else { return };
            let fg = view.color();
            let table = view.buffer().tag_table();
            for (name, alpha) in TEXT_TINTS {
                if let Some(tag) = table.lookup(name) {
                    let color = gdk::RGBA::new(fg.red(), fg.green(), fg.blue(), fg.alpha() * alpha);
                    tag.set_foreground_rgba(Some(&color));
                }
            }
        }
    };
    // The new sheet is in place once GTK has restyled, so wait for idle.
    let later = {
        let apply = apply.clone();
        move || {
            let apply = apply.clone();
            glib::idle_add_local_once(move || apply());
        }
    };
    {
        let later = later.clone();
        view.connect_map(move |_| later());
    }
    if let Some(settings) = gtk::Settings::default() {
        for property in [
            "gtk-application-prefer-dark-theme",
            "gtk-interface-color-scheme",
            "gtk-theme-name",
        ] {
            if settings.find_property(property).is_some() {
                let later = later.clone();
                settings.connect_notify_local(Some(property), move |_, _| later());
            }
        }
    }
}
