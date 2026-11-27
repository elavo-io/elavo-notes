//! Elavo Notes, shown as "Notes".
//!
//! ```text
//! elavo-notes                  the main window
//! elavo-notes --open TITLE     open the first note whose title contains TITLE
//! elavo-notes --search TEXT    start with a search
//! elavo-notes --new            start a new note
//! elavo-notes --rename         ask to rename the open note
//! elavo-notes --delete         ask to delete the open note
//! elavo-notes --folders       start with the folder sidebar open
//! elavo-notes --rich           start in Rich mode for this session
//! elavo-notes --markdown       start in Markdown source mode for this session
//! ```
//!
//! Notes live in `$XDG_DATA_HOME/elavo/notes/` (`ELAVO_NOTES_DIR` overrides it).

mod markdown;
mod rich_editor;
mod share;
mod style;
mod window;

use std::cell::RefCell;
use std::rc::Rc;

use elavo_notes_core::settings::EditorMode;
use gtk::prelude::*;
use gtk::{gio, glib};

pub const APP_ID: &str = "io.elavo.Notes";

fn value_after(args: &[String], flag: &str) -> Option<String> {
    args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned()
}

fn main() -> glib::ExitCode {
    // Dialogs that are not the application's windows take their Wayland
    // app_id from the program name, so the dock and the panel group them
    // with this app. Same pattern as Elavo Files.
    glib::set_prgname(Some(APP_ID));

    let args: Vec<String> = std::env::args().collect();
    let mode_override = if args.iter().any(|a| a == "--markdown") {
        Some(EditorMode::Markdown)
    } else if args.iter().any(|a| a == "--rich") {
        Some(EditorMode::Rich)
    } else {
        None
    };
    let options = window::Options {
        open: value_after(&args, "--open"),
        search: value_after(&args, "--search"),
        new_note: args.iter().any(|a| a == "--new"),
        confirm_delete: args.iter().any(|a| a == "--delete"),
        rename: args.iter().any(|a| a == "--rename"),
        show_folders: args.iter().any(|a| a == "--folders"),
        mode_override,
    };
    let app = gtk::Application::builder().application_id(APP_ID).build();
    let ui: Rc<RefCell<Option<Rc<window::Ui>>>> = Rc::new(RefCell::new(None));

    let held = ui.clone();
    app.connect_startup(move |app| {
        follow_color_scheme();
        style::load_css();
        let quit = gio::SimpleAction::new("quit", None);
        let weak = app.downgrade();
        let held = held.clone();
        quit.connect_activate(move |_, _| {
            if let Some(ui) = held.borrow().as_ref() {
                ui.save_now();
                ui.window.close();
            }
            if let Some(app) = weak.upgrade() {
                app.quit();
            }
        });
        app.add_action(&quit);
        app.set_accels_for_action("app.quit", &["<Control>q"]);

        // The panel's global menu reads this; the window doesn't draw it.
        let menu = build_menu();

        app.set_menubar(Some(&menu));
    });

    let held = ui.clone();
    app.connect_activate(move |app| {
        if let Some(existing) = held.borrow().as_ref() {
            existing.window.present();
            return;
        }
        let dir = elavo_notes_core::default_dir();
        let notes = match elavo_notes_core::Notes::open(&dir) {
            Ok(notes) => notes,
            Err(error) => {
                eprintln!("Notes can't use {}: {error}", dir.display());
                app.quit();
                return;
            }
        };
        let built = window::Ui::build(app, notes, options.clone());
        built.window.present();
        held.replace(Some(built));
    });

    // GApplication would reject our own flags, so it gets only the program name.
    let program: Vec<String> = args.into_iter().take(1).collect();
    app.run_with_args(&program)
}

/// Send with LocalSend, Email, Export: the toolbar's Share menu and the
/// File menu's last section.
pub fn share_menu() -> gio::Menu {
    let share = gio::Menu::new();
    share.append(Some("Send with LocalSend…"), Some("win.share-localsend"));
    share.append(Some("Email Note…"), Some("win.share-email"));
    share.append(Some("Export…"), Some("win.export"));
    share
}

/// Follow the desktop's light/dark setting.
fn follow_color_scheme() {
    let Some(source) = gio::SettingsSchemaSource::default() else { return };
    let Some(schema) = source.lookup("org.gnome.desktop.interface", true) else { return };
    if !schema.has_key("color-scheme") {
        return;
    }
    let settings = gio::Settings::new("org.gnome.desktop.interface");
    let apply = |settings: &gio::Settings| {
        if let Some(gtk_settings) = gtk::Settings::default() {
            set_gtk_dark(
                &gtk_settings,
                settings.string("color-scheme") == "prefer-dark",
            );
        }
    };
    apply(&settings);
    settings.connect_changed(Some("color-scheme"), move |s, _| apply(s));
    std::mem::forget(settings);
}

fn build_menu() -> gio::Menu {
    let menu = gio::Menu::new();
    // No menu named for the app: the panel's own bold application menu
    // (About, Hide, Quit) comes first and carries the app's name.
    let file = gio::Menu::new();
    file.append(Some("New Note"), Some("win.new-note"));
    file.append(Some("New Folder…"), Some("win.new-folder"));
    file.append(Some("Rename…"), Some("win.rename-note"));
    file.append(Some("Delete Note…"), Some("win.delete-note"));
    file.append_section(None, &share_menu());
    menu.append_submenu(Some("File"), &file);

    let edit = gio::Menu::new();
    edit.append(Some("Find"), Some("win.find"));
    menu.append_submenu(Some("Edit"), &edit);

    let format = gio::Menu::new();
    format.append(Some("Heading 1"), Some("win.heading-1"));
    format.append(Some("Heading 2"), Some("win.heading-2"));
    format.append(Some("Heading 3"), Some("win.heading-3"));
    format.append(Some("Body"), Some("win.heading-0"));
    let inline_section = gio::Menu::new();
    inline_section.append(Some("Bold"), Some("win.bold"));
    inline_section.append(Some("Italic"), Some("win.italic"));
    format.append_section(None, &inline_section);
    let list_section = gio::Menu::new();
    list_section.append(Some("Bulleted List"), Some("win.bullet-list"));
    list_section.append(Some("Numbered List"), Some("win.numbered-list"));
    list_section.append(Some("Checklist"), Some("win.checklist"));
    list_section.append(Some("Toggle Checkbox"), Some("win.toggle-checkbox"));
    format.append_section(None, &list_section);
    menu.append_submenu(Some("Format"), &format);

    let view = gio::Menu::new();
    view.append(Some("Show Folders"), Some("win.toggle-sidebar"));
    view.append(Some("Plain Markdown"), Some("win.toggle-markdown"));
    menu.append_submenu(Some("View"), &view);
    menu
}

/// Load the light or dark sheet for `dark`. GTK 4.24 picks the sheet from
/// `gtk-interface-color-scheme`, and `gtk-application-prefer-dark-theme`
/// reloads the sheet before it updates that value, so one call alone loads
/// the sheet of the previous scheme. Set the scheme first where GTK has it,
/// then set the old property twice so the reload sees the new scheme. The
/// theme name is left alone so accent changes still reach the app.
fn set_gtk_dark(settings: &gtk::Settings, dark: bool) {
    let scheme = settings
        .find_property("gtk-interface-color-scheme")
        .and_then(|pspec| {
            let class = gtk::glib::EnumClass::with_type(pspec.value_type())?;
            class.to_value_by_nick(if dark { "dark" } else { "light" })
        });
    if let Some(value) = &scheme {
        settings.set_property_from_value("gtk-interface-color-scheme", value);
    }
    settings.set_gtk_application_prefer_dark_theme(dark);
    settings.set_gtk_application_prefer_dark_theme(dark);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect_labels(model: &gio::MenuModel, out: &mut Vec<(String, Option<String>)>) {
        for i in 0..model.n_items() {
            let label = model.item_attribute_value(i, "label", None).and_then(|v| v.get::<String>());
            let action = model.item_attribute_value(i, "action", None).and_then(|v| v.get::<String>());
            if let Some(label) = label {
                out.push((label, action));
            }
            for link in [gio::MENU_LINK_SUBMENU, gio::MENU_LINK_SECTION] {
                if let Some(sub) = model.item_link(i, link) {
                    collect_labels(&sub, out);
                }
            }
        }
    }

    #[test]
    fn menu_has_no_ai_items() {
        let menu = build_menu();
        let mut items = Vec::new();
        collect_labels(menu.upcast_ref(), &mut items);
        // The panel draws the app-named menu; Notes exports none of its own.
        assert!(!items.iter().any(|(l, _)| l == "Notes"), "a menu named Notes would repeat the panel's");
        assert!(!items.iter().any(|(l, _)| l.contains("Accounts")));
        assert!(!items.iter().any(|(l, a)| l.starts_with("Quit") || a.as_deref() == Some("app.quit")), "the panel provides Quit");
        for needed in ["win.share-localsend", "win.share-email", "win.export"] {
            assert!(items.iter().any(|(_, a)| a.as_deref() == Some(needed)), "File menu lacks {needed}");
        }
        for (label, action) in &items {
            let lower = label.to_lowercase();
            assert!(!lower.split(|c: char| !c.is_alphanumeric()).any(|w| w == "ai"), "unexpected AI menu item in Notes: {label:?}");
            assert!(!action.as_deref().unwrap_or("").split(|c: char| !c.is_alphanumeric()).any(|w| w == "ai"), "unexpected AI action in Notes");
        }
    }

    #[test]
    #[ignore = "needs a nested Wayland display"]
    fn show_menu_for_screenshot() {
        let app = gtk::Application::builder()
            .application_id("io.elavo.Notes.MenuShot")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gio::Cancellable>).unwrap();
        follow_color_scheme();
        let window = gtk::ApplicationWindow::builder()
            .application(&app)
            .title("Notes Menu")
            .default_width(420)
            .default_height(300)
            .build();
        let menu = build_menu();
        let bar = gtk::PopoverMenuBar::from_model(Some(&menu));
        let sub = menu.item_link(0, gio::MENU_LINK_SUBMENU).unwrap();
        let popover = gtk::PopoverMenu::from_model(Some(&sub));
        let anchor = gtk::Button::with_label("File");
        popover.set_parent(&anchor);
        let vbox = gtk::Box::new(gtk::Orientation::Vertical, 0);
        vbox.append(&bar);
        vbox.append(&anchor);
        window.set_child(Some(&vbox));
        window.present();
        let ctx = glib::MainContext::default();
        let d1 = std::time::Instant::now() + std::time::Duration::from_millis(200);
        while std::time::Instant::now() < d1 {
            while ctx.iteration(false) {}
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        popover.popup();
        let d2 = std::time::Instant::now() + std::time::Duration::from_millis(1200);
        while std::time::Instant::now() < d2 {
            while ctx.iteration(false) {}
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        window.close();
    }
}
