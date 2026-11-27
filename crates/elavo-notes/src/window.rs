//! The Notes window: folders (hidden until asked for), the note list, and the
//! editor on the right.
//!
//! Notes save themselves: a short pause after typing writes the file
//! (renaming it when the title changes), and so do switching notes,
//! closing the window and quitting. A note left empty is removed when
//! you move away from it. Delete moves the file to the desktop Trash
//! after asking.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use elavo_notes_core::settings::{EditorMode, NotesSettings};
use elavo_notes_core::{tags_of, Note, Notes};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};

use crate::style::{confirm_dialog, label, list_date, long_date, month_heading};
use crate::{markdown, rich_editor};

const SAVE_AFTER: Duration = Duration::from_millis(700);

#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Open the note with this title (screenshots, testing).
    pub open: Option<String>,
    pub search: Option<String>,
    pub new_note: bool,
    pub confirm_delete: bool,
    pub rename: bool,
    /// Start with the folder sidebar open (screenshots, testing).
    pub show_folders: bool,
    pub mode_override: Option<EditorMode>,
}

type Action = Box<dyn Fn(&Rc<Ui>)>;

/// What the folder sidebar has selected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Every note, in every folder.
    All,
    /// Notes not in a folder.
    Top,
    Folder(String),
    Tag(String),
}

impl Scope {
    fn title(&self) -> String {
        match self {
            Scope::All => "All Notes".into(),
            Scope::Top => "Notes".into(),
            Scope::Folder(path) => path.rsplit('/').next().unwrap_or(path).to_string(),
            Scope::Tag(tag) => format!("#{tag}"),
        }
    }

    fn includes(&self, note: &Note) -> bool {
        match self {
            Scope::All => true,
            Scope::Top => note.folder.is_empty(),
            Scope::Folder(path) => &note.folder == path,
            Scope::Tag(tag) => tags_of(&note.text).contains(tag),
        }
    }
}

pub struct Ui {
    pub window: gtk::ApplicationWindow,
    notes: Notes,
    list: gtk::ListBox,
    search: gtk::SearchEntry,
    /// Under the title in the title bar: `917 notes`.
    count: gtk::Label,
    heading: gtk::Label,
    folder_revealer: gtk::Revealer,
    folder_list: gtk::ListBox,
    sidebar_toggle: gtk::ToggleButton,
    scope: RefCell<Scope>,
    /// What each folder sidebar row selects (`None` for a heading).
    scopes: RefCell<Vec<Option<Scope>>>,
    stack: gtk::Stack,
    editor: gtk::TextView,
    buffer: gtk::TextBuffer,
    date: gtk::Label,
    delete_button: gtk::Button,
    format_controls: gtk::Box,
    btn_h1: gtk::ToggleButton,
    btn_h2: gtk::ToggleButton,
    btn_h3: gtk::ToggleButton,
    btn_bold: gtk::ToggleButton,
    btn_italic: gtk::ToggleButton,
    btn_bullet: gtk::ToggleButton,
    btn_number: gtk::ToggleButton,
    btn_check: gtk::ToggleButton,
    btn_markdown: gtk::ToggleButton,
    settings_path: PathBuf,
    mode: Cell<EditorMode>,
    updating_toolbar: Cell<bool>,
    pending_bold: Cell<Option<bool>>,
    pending_italic: Cell<Option<bool>>,
    pending_at_offset: Cell<Option<i32>>,
    last_insert: Cell<Option<(i32, i32)>>,
    /// The path shown by each list row, in order.
    rows: RefCell<Vec<PathBuf>>,
    current: RefCell<Option<PathBuf>>,
    /// The file time when the open note was loaded or saved.
    loaded_at: Cell<Option<SystemTime>>,
    loading: Cell<bool>,
    rebuilding: Cell<bool>,
    dirty: Cell<bool>,
    save_timer: RefCell<Option<glib::SourceId>>,
    error: RefCell<Option<String>>,
}

impl Ui {
    pub fn build(app: &gtk::Application, notes: Notes, options: Options) -> Rc<Ui> {
        Self::build_with_settings(app, notes, options, NotesSettings::default_path())
    }

    pub fn build_with_settings(
        app: &gtk::Application,
        notes: Notes,
        options: Options,
        settings_path: PathBuf,
    ) -> Rc<Ui> {
        let saved_settings = NotesSettings::load(&settings_path).unwrap_or_default();
        let initial_mode = options.mode_override.unwrap_or(saved_settings.mode);

        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title("Notes")
            .default_width(1180)
            .default_height(680)
            .show_menubar(false)
            .css_classes(["elavo-notes"])
            .build();

        let header = gtk::HeaderBar::new();
        let sidebar_toggle = gtk::ToggleButton::builder()
            .icon_name("sidebar-show-symbolic")
            .tooltip_text("Show Folders (Ctrl+Alt+S)")
            .css_classes(["flat", "en-sidebar-toggle"])
            
            .valign(gtk::Align::Center)
            .vexpand(false)
            .build();
        let heading = label("All Notes", &["en-heading"]);
        let count = label("", &["en-subheading"]);
        let title_box = gtk::Box::builder().orientation(gtk::Orientation::Vertical).valign(gtk::Align::Center).margin_start(6).margin_end(10).build();
        title_box.append(&heading);
        title_box.append(&count);
        let more_menu = gio::Menu::new();
        let note_section = gio::Menu::new();
        note_section.append(Some("Rename…"), Some("win.rename-note"));
        note_section.append(Some("Delete Note…"), Some("win.delete-note"));
        more_menu.append_section(None, &note_section);
        let folder_section = gio::Menu::new();
        folder_section.append(Some("New Folder…"), Some("win.new-folder"));
        more_menu.append_section(None, &folder_section);
        let more = gtk::MenuButton::builder().icon_name("view-more-symbolic").tooltip_text("More").menu_model(&more_menu).css_classes(["en-round"]).valign(gtk::Align::Center).vexpand(false).build();
        let new_button = gtk::Button::builder().icon_name("document-edit-symbolic").tooltip_text("New Note (Ctrl+N)").action_name("win.new-note").css_classes(["en-round"]).valign(gtk::Align::Center).vexpand(false).build();
        let delete_button = gtk::Button::builder().icon_name("user-trash-symbolic").tooltip_text("Delete Note").action_name("win.delete-note").css_classes(["en-round"]).valign(gtk::Align::Center).vexpand(false).build();
        header.pack_start(&sidebar_toggle);
        header.pack_start(&title_box);
        header.pack_start(&more);
        header.pack_start(&new_button);
        header.pack_start(&delete_button);

        // The note list: month headings, then the notes.
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Single).css_classes(["en-notes"]).build();
        list.set_header_func(|row, before| {
            let name = row.widget_name();
            if before.is_none_or(|b| b.widget_name() != name) {
                row.set_header(Some(&label(&name, &["en-month"])));
            } else {
                row.set_header(None::<&gtk::Widget>);
            }
        });
        let sidebar = gtk::Box::builder().orientation(gtk::Orientation::Vertical).width_request(300).css_classes(["en-sidebar"]).build();
        sidebar.append(&gtk::ScrolledWindow::builder().child(&list).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build());

        // The search field sits in the title bar, on the right.
        let search = gtk::SearchEntry::builder().placeholder_text("Search").width_chars(22).valign(gtk::Align::Center).vexpand(false).build();
        // Keep the theme's `search` class (css_classes() would replace it).
        search.add_css_class("en-search");
        header.pack_end(&search);
        // Share sits beside the search field, with the same round look.
        let share = gtk::MenuButton::builder().icon_name("send-to-symbolic").tooltip_text("Share").menu_model(&crate::share_menu()).css_classes(["en-round"]).valign(gtk::Align::Center).vexpand(false).build();
        header.pack_end(&share);

        // The folders: hidden until the title bar button is pressed.
        let folder_list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Single).css_classes(["en-folder-list"]).build();
        let new_folder = gtk::Button::builder()
            .child(&{
                let row = gtk::Box::builder().spacing(8).build();
                row.append(&gtk::Image::from_icon_name("folder-new-symbolic"));
                row.append(&gtk::Label::new(Some("New Folder")));
                row
            })
            .action_name("win.new-folder")
            .css_classes(["flat", "en-new-folder"])
            .halign(gtk::Align::Start)
            .build();
        let folders = gtk::Box::builder().orientation(gtk::Orientation::Vertical).width_request(236).css_classes(["en-folders"]).build();
        folders.append(&gtk::ScrolledWindow::builder().child(&folder_list).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build());
        folders.append(&new_folder);
        let folder_revealer = gtk::Revealer::builder().transition_type(gtk::RevealerTransitionType::SlideRight).reveal_child(options.show_folders).child(&folders).build();
        sidebar_toggle.set_active(options.show_folders);
        let revealer = folder_revealer.clone();
        sidebar_toggle.connect_toggled(move |toggle| revealer.set_reveal_child(toggle.is_active()));

        // Formatting: Aa opens the styles, the checklist button sits beside it.
        let btn_h1 = gtk::ToggleButton::builder().label("H1").tooltip_text("Heading 1 (Ctrl+1)").css_classes(["flat", "en-fmt-btn"]).focus_on_click(false).build();
        let btn_h2 = gtk::ToggleButton::builder().label("H2").tooltip_text("Heading 2 (Ctrl+2)").css_classes(["flat", "en-fmt-btn"]).focus_on_click(false).build();
        let btn_h3 = gtk::ToggleButton::builder().label("H3").tooltip_text("Heading 3 (Ctrl+3)").css_classes(["flat", "en-fmt-btn"]).focus_on_click(false).build();
        let btn_bold = gtk::ToggleButton::builder().icon_name("format-text-bold-symbolic").tooltip_text("Bold (Ctrl+B)").css_classes(["flat", "en-fmt-btn"]).focus_on_click(false).build();
        let btn_italic = gtk::ToggleButton::builder().icon_name("format-text-italic-symbolic").tooltip_text("Italic (Ctrl+I)").css_classes(["flat", "en-fmt-btn"]).focus_on_click(false).build();
        let btn_bullet = gtk::ToggleButton::builder().icon_name("view-list-bullet-symbolic").tooltip_text("Bulleted List (Ctrl+Shift+8)").css_classes(["flat", "en-fmt-btn"]).focus_on_click(false).build();
        let btn_number = gtk::ToggleButton::builder().icon_name("view-list-ordered-symbolic").tooltip_text("Numbered List (Ctrl+Shift+7)").css_classes(["flat", "en-fmt-btn"]).focus_on_click(false).build();
        let btn_check = gtk::ToggleButton::builder().icon_name("checkbox-checked-symbolic").tooltip_text("Checklist (Ctrl+Shift+L)").css_classes(["flat", "en-pill-btn"]).focus_on_click(false).valign(gtk::Align::Center).vexpand(false).build();
        btn_check.set_sensitive(initial_mode == EditorMode::Rich);

        let format_controls = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(2).build();
        format_controls.append(&btn_h1);
        format_controls.append(&btn_h2);
        format_controls.append(&btn_h3);
        format_controls.append(&gtk::Separator::builder().orientation(gtk::Orientation::Vertical).css_classes(["en-toolbar-sep"]).build());
        format_controls.append(&btn_bold);
        format_controls.append(&btn_italic);
        format_controls.append(&gtk::Separator::builder().orientation(gtk::Orientation::Vertical).css_classes(["en-toolbar-sep"]).build());
        format_controls.append(&btn_bullet);
        format_controls.append(&btn_number);
        format_controls.set_sensitive(initial_mode == EditorMode::Rich);

        let md_box = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(5).build();
        md_box.append(&gtk::Image::from_icon_name("format-text-plaintext-symbolic"));
        md_box.append(&gtk::Label::new(Some("Plain Markdown")));
        let btn_markdown = gtk::ToggleButton::builder()
            .child(&md_box)
            .active(initial_mode == EditorMode::Markdown)
            .tooltip_text("Toggle plain Markdown source mode (Ctrl+Shift+M)")
            .css_classes(["flat", "en-mode-btn"])
            .focus_on_click(false)
            .build();
        let styles = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).margin_top(6).margin_bottom(6).margin_start(6).margin_end(6).build();
        styles.append(&format_controls);
        styles.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        styles.append(&btn_markdown);
        let aa = gtk::MenuButton::builder()
            .label("Aa")
            .tooltip_text("Format")
            .popover(&gtk::Popover::builder().child(&styles).build())
            .css_classes(["flat", "en-aa"])
            .valign(gtk::Align::Center)
            .vexpand(false)
            .build();
        let pill = gtk::Box::builder()
            .spacing(14)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .vexpand(false)
            .hexpand(false)
            .css_classes(["en-pill"])
            .build();
        pill.append(&aa);
        pill.append(&btn_check);
        header.set_title_widget(Some(&pill));
        window.set_titlebar(Some(&header));

        // Editor pane.
        let buffer = gtk::TextBuffer::new(None);
        markdown::install_tags(&buffer);
        rich_editor::install_tags(&buffer);
        let editor = gtk::TextView::builder()
            .buffer(&buffer)
            .wrap_mode(gtk::WrapMode::WordChar)
            .left_margin(48)
            .right_margin(48)
            .top_margin(18)
            .bottom_margin(48)
            .pixels_below_lines(3)
            .css_classes(["en-editor"])
            .vexpand(true)
            .build();
        crate::style::follow_text_tints(&editor);
        let date = gtk::Label::builder().css_classes(["en-editor-date"]).halign(gtk::Align::Center).build();
        let editor_page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        editor_page.append(&date);
        editor_page.append(&gtk::ScrolledWindow::builder().child(&editor).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build());

        let stack = gtk::Stack::builder().hexpand(true).build();
        stack.add_named(&editor_page, Some("editor"));
        stack.add_named(&empty_page("accessories-text-editor-symbolic", "No Notes", "Notes you write stay on this computer.", true), Some("empty"));
        stack.add_named(&empty_page("document-edit-symbolic", "No Note Selected", "Choose a note, or start a new one.", true), Some("none"));
        stack.add_named(&empty_page("system-search-symbolic", "No Results", "Try other words, or clear the search.", false), Some("noresults"));
        stack.add_named(&empty_page("folder-symbolic", "No Notes Here", "Make a note, or move one into this folder.", true), Some("emptyfolder"));

        let body = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        body.append(&folder_revealer);
        body.append(&sidebar);
        body.append(&stack);
        window.set_child(Some(&body));

        let ui = Rc::new(Ui {
            window,
            notes,
            list,
            search,
            count,
            heading,
            folder_revealer,
            folder_list,
            sidebar_toggle,
            scope: RefCell::new(Scope::All),
            scopes: RefCell::new(Vec::new()),
            stack,
            editor,
            buffer,
            date,
            delete_button,
            format_controls,
            btn_h1,
            btn_h2,
            btn_h3,
            btn_bold,
            btn_italic,
            btn_bullet,
            btn_number,
            btn_check,
            btn_markdown,
            settings_path,
            mode: Cell::new(initial_mode),
            updating_toolbar: Cell::new(false),
            pending_bold: Cell::new(None),
            pending_italic: Cell::new(None),
            pending_at_offset: Cell::new(None),
            last_insert: Cell::new(None),
            rows: RefCell::new(Vec::new()),
            current: RefCell::new(None),
            loaded_at: Cell::new(None),
            loading: Cell::new(false),
            rebuilding: Cell::new(false),
            dirty: Cell::new(false),
            save_timer: RefCell::new(None),
            error: RefCell::new(None),
        });
        ui.connect();
        ui.install_actions(app);
        ui.reload_list(None);
        ui.apply_options(options);
        ui
    }

    fn on_checkbox_toggled(self: &Rc<Self>) -> Rc<dyn Fn()> {
        let weak = Rc::downgrade(self);
        Rc::new(move || {
            let Some(ui) = weak.upgrade() else { return };
            if ui.loading.get() {
                return;
            }
            ui.dirty.set(true);
            ui.schedule_save();
        })
    }

    fn connect(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.list.connect_row_selected(move |_, row| {
            let (Some(ui), Some(row)) = (weak.upgrade(), row) else { return };
            if ui.rebuilding.get() {
                return;
            }
            let Some(path) = ui.rows.borrow().get(row.index() as usize).cloned() else { return };
            if ui.current.borrow().as_deref() == Some(path.as_path()) {
                return;
            }
            ui.leave_current();
            ui.open(&path);
        });

        let weak = Rc::downgrade(self);
        self.folder_list.connect_row_selected(move |_, row| {
            let (Some(ui), Some(row)) = (weak.upgrade(), row) else { return };
            if ui.rebuilding.get() {
                return;
            }
            let scope = ui.scopes.borrow().get(row.index() as usize).cloned().flatten();
            if let Some(scope) = scope {
                ui.set_scope(scope);
            }
        });

        let weak = Rc::downgrade(self);
        self.buffer.connect_insert_text(move |_, loc, text| {
            let Some(ui) = weak.upgrade() else { return };
            if ui.loading.get() || ui.mode.get() != EditorMode::Rich {
                return;
            }
            let off = loc.offset();
            let len = text.chars().count() as i32;
            ui.last_insert.set(Some((off, len)));
            if ui.pending_at_offset.get() == Some(off) {
                ui.pending_at_offset.set(Some(off + len));
            }
        });

        let weak = Rc::downgrade(self);
        self.buffer.connect_mark_set(move |_, loc, mark| {
            let Some(ui) = weak.upgrade() else { return };
            if ui.loading.get() || mark.name().as_deref() != Some("insert") {
                return;
            }
            if ui.pending_at_offset.get() != Some(loc.offset()) {
                ui.pending_bold.set(None);
                ui.pending_italic.set(None);
                ui.pending_at_offset.set(None);
            }
            ui.update_toolbar();
        });

        let weak = Rc::downgrade(self);
        self.buffer.connect_changed(move |_| {
            let Some(ui) = weak.upgrade() else { return };
            if ui.loading.get() {
                return;
            }
            match ui.mode.get() {
                EditorMode::Markdown => markdown::apply(&ui.buffer),
                EditorMode::Rich => {
                    if let Some((off, len)) = ui.last_insert.take() {
                        if len > 0 {
                            let a = ui.buffer.iter_at_offset(off);
                            let b = ui.buffer.iter_at_offset(off + len);
                            match ui.pending_bold.get() {
                                Some(true) => ui.buffer.apply_tag_by_name(rich_editor::TAG_BOLD, &a, &b),
                                Some(false) => ui.buffer.remove_tag_by_name(rich_editor::TAG_BOLD, &a, &b),
                                None => {}
                            }
                            match ui.pending_italic.get() {
                                Some(true) => ui.buffer.apply_tag_by_name(rich_editor::TAG_ITALIC, &a, &b),
                                Some(false) => ui.buffer.remove_tag_by_name(rich_editor::TAG_ITALIC, &a, &b),
                                None => {}
                            }
                        }
                    }
                    rich_editor::normalize_buffer(&ui.buffer);
                }
            }
            ui.update_toolbar();
            ui.dirty.set(true);
            ui.schedule_save();
        });

        let editor_keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        editor_keys.connect_key_pressed(move |_, key, _, mods| {
            let Some(ui) = weak.upgrade() else { return glib::Propagation::Proceed };
            if ui.mode.get() != EditorMode::Rich {
                return glib::Propagation::Proceed;
            }
            if rich_editor::handle_key(&ui.editor, &ui.buffer, key, mods, ui.on_checkbox_toggled()) {
                ui.update_toolbar();
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        self.editor.add_controller(editor_keys);

        let wire_toggle = |btn: &gtk::ToggleButton, f: fn(&Rc<Self>)| {
            let weak = Rc::downgrade(self);
            btn.connect_toggled(move |_| {
                let Some(ui) = weak.upgrade() else { return };
                if ui.updating_toolbar.get() {
                    return;
                }
                f(&ui);
                ui.editor.grab_focus();
            });
        };
        wire_toggle(&self.btn_h1, |ui| ui.apply_heading(Some(1)));
        wire_toggle(&self.btn_h2, |ui| ui.apply_heading(Some(2)));
        wire_toggle(&self.btn_h3, |ui| ui.apply_heading(Some(3)));
        wire_toggle(&self.btn_bold, |ui| ui.apply_bold());
        wire_toggle(&self.btn_italic, |ui| ui.apply_italic());
        wire_toggle(&self.btn_bullet, |ui| ui.apply_bullet_list());
        wire_toggle(&self.btn_number, |ui| ui.apply_numbered_list());
        wire_toggle(&self.btn_check, |ui| ui.apply_checklist());

        let weak = Rc::downgrade(self);
        self.btn_markdown.connect_toggled(move |btn| {
            let Some(ui) = weak.upgrade() else { return };
            if ui.updating_toolbar.get() {
                return;
            }
            let next = if btn.is_active() { EditorMode::Markdown } else { EditorMode::Rich };
            ui.set_mode(next);
            ui.editor.grab_focus();
        });

        let weak = Rc::downgrade(self);
        self.search.connect_search_changed(move |_| {
            let Some(ui) = weak.upgrade() else { return };
            if ui.rebuilding.get() {
                return;
            }
            ui.save_now();
            let current = ui.current.borrow().clone();
            ui.reload_list(current.as_deref());
            ui.open_first_result_if_hidden();
        });

        let weak = Rc::downgrade(self);
        self.window.connect_close_request(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.leave_current();
            }
            glib::Propagation::Proceed
        });

        // Pick up notes changed by something else when the window comes back.
        let weak = Rc::downgrade(self);
        self.window.connect_is_active_notify(move |window| {
            let Some(ui) = weak.upgrade() else { return };
            if !window.is_active() || ui.dirty.get() {
                return;
            }
            let current = ui.current.borrow().clone();
            ui.reload_list(current.as_deref());
            if let Some(path) = current {
                let on_disk = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
                if on_disk.is_none() {
                    ui.show_nothing();
                } else if on_disk != ui.loaded_at.get() {
                    ui.open(&path);
                }
            }
        });

        // Right-click a note: Rename…, Move to, Delete….
        let click = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
        let weak = Rc::downgrade(self);
        click.connect_pressed(move |_, _, x, y| {
            let Some(ui) = weak.upgrade() else { return };
            let Some(row) = ui.list.row_at_y(y as i32) else { return };
            ui.list.select_row(Some(&row));
            let popover = gtk::PopoverMenu::from_model(Some(&ui.note_menu()));
            popover.set_parent(&ui.list);
            popover.set_has_arrow(false);
            popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
            popover.connect_closed(|p| {
                let p = p.clone();
                glib::idle_add_local_once(move || p.unparent());
            });
            popover.popup();
        });
        self.list.add_controller(click);
    }

    fn install_actions(self: &Rc<Self>, app: &gtk::Application) {
        let add = |name: &str, f: Action| {
            let action = gio::SimpleAction::new(name, None);
            let weak = Rc::downgrade(self);
            action.connect_activate(move |_, _| {
                if let Some(ui) = weak.upgrade() {
                    f(&ui);
                }
            });
            self.window.add_action(&action);
        };
        add("new-note", Box::new(|ui| ui.new_note()));
        add("delete-note", Box::new(|ui| ui.confirm_delete()));
        add("rename-note", Box::new(|ui| ui.rename_dialog()));
        add("new-folder", Box::new(|ui| ui.new_folder_dialog()));
        add("share-localsend", Box::new(|ui| ui.share_localsend()));
        add("share-email", Box::new(|ui| ui.share_email()));
        add("export", Box::new(|ui| ui.export_dialog()));
        add("toggle-sidebar", Box::new(|ui| ui.sidebar_toggle.set_active(!ui.folder_revealer.reveals_child())));
        let move_note = gio::SimpleAction::new("move-note", Some(glib::VariantTy::STRING));
        let weak = Rc::downgrade(self);
        move_note.connect_activate(move |_, target| {
            if let (Some(ui), Some(folder)) = (weak.upgrade(), target.and_then(|t| t.get::<String>())) {
                ui.move_current(&folder);
            }
        });
        self.window.add_action(&move_note);
        add("find", Box::new(|ui| {
            ui.search.grab_focus();
        }));
        add("heading-1", Box::new(|ui| ui.apply_heading(Some(1))));
        add("heading-2", Box::new(|ui| ui.apply_heading(Some(2))));
        add("heading-3", Box::new(|ui| ui.apply_heading(Some(3))));
        add("heading-0", Box::new(|ui| ui.apply_heading(None)));
        add("bold", Box::new(|ui| ui.apply_bold()));
        add("italic", Box::new(|ui| ui.apply_italic()));
        add("bullet-list", Box::new(|ui| ui.apply_bullet_list()));
        add("numbered-list", Box::new(|ui| ui.apply_numbered_list()));
        add("checklist", Box::new(|ui| ui.apply_checklist()));
        add("toggle-checkbox", Box::new(|ui| ui.apply_toggle_checkbox()));
        add("toggle-markdown", Box::new(|ui| {
            let next = match ui.mode.get() {
                EditorMode::Rich => EditorMode::Markdown,
                EditorMode::Markdown => EditorMode::Rich,
            };
            ui.set_mode(next);
        }));

        app.set_accels_for_action("win.new-note", &["<Control>n"]);
        app.set_accels_for_action("win.delete-note", &["<Control>BackSpace"]);
        app.set_accels_for_action("win.rename-note", &["F2"]);
        app.set_accels_for_action("win.export", &["<Control><Shift>e"]);
        app.set_accels_for_action("win.find", &["<Control>f"]);
        app.set_accels_for_action("win.toggle-sidebar", &["<Control><Alt>s"]);
        app.set_accels_for_action("win.heading-1", &["<Control>1"]);
        app.set_accels_for_action("win.heading-2", &["<Control>2"]);
        app.set_accels_for_action("win.heading-3", &["<Control>3"]);
        app.set_accels_for_action("win.heading-0", &["<Control>0"]);
        app.set_accels_for_action("win.bold", &["<Control>b"]);
        app.set_accels_for_action("win.italic", &["<Control>i"]);
        app.set_accels_for_action("win.bullet-list", &["<Control><Shift>8", "<Control><Shift>asterisk"]);
        app.set_accels_for_action("win.numbered-list", &["<Control><Shift>7", "<Control><Shift>ampersand"]);
        app.set_accels_for_action("win.checklist", &["<Control><Shift>l"]);
        app.set_accels_for_action("win.toggle-checkbox", &["<Control><Shift>x"]);
        app.set_accels_for_action("win.toggle-markdown", &["<Control><Shift>m"]);
    }

    fn apply_options(self: &Rc<Self>, options: Options) {
        if let Some(text) = options.search {
            self.rebuilding.set(true);
            self.search.set_text(&text);
            self.rebuilding.set(false);
            self.reload_list(None);
            self.open_first_result_if_hidden();
        }
        if let Some(title) = options.open {
            let wanted = title.to_lowercase();
            let found = self.notes.list().unwrap_or_default().into_iter().find(|n| n.title.to_lowercase().contains(&wanted));
            if let Some(note) = found {
                self.open(&note.path);
                self.reload_list(Some(&note.path));
            }
        }
        if options.new_note {
            self.new_note();
        }
        // Like macOS Notes, start on the newest note.
        if self.current.borrow().is_none() && self.search.text().is_empty() {
            let first = self.rows.borrow().first().cloned();
            if let Some(path) = first {
                self.open(&path);
                self.reload_list(Some(&path));
            }
        }
        let weak = Rc::downgrade(self);
        self.window.connect_map(move |_| {
            let weak = weak.clone();
            glib::idle_add_local_once(move || {
                if let Some(ui) = weak.upgrade() {
                    if ui.current.borrow().is_some() && ui.search.text().is_empty() {
                        ui.editor.grab_focus();
                    } else if ui.rows.borrow().is_empty() && ui.search.text().is_empty() {
                        GtkWindowExt::set_focus(&ui.window, None::<&gtk::Widget>);
                    }
                }
            });
        });
        if options.confirm_delete || options.rename {
            let weak = Rc::downgrade(self);
            self.window.connect_map(move |_| {
                let weak = weak.clone();
                glib::timeout_add_local_once(Duration::from_millis(400), move || {
                    if let Some(ui) = weak.upgrade() {
                        if options.confirm_delete {
                            ui.confirm_delete();
                        } else {
                            ui.rename_dialog();
                        }
                    }
                });
            });
        }
    }

    // Formatting & mode switching.

    pub fn set_mode(self: &Rc<Self>, next: EditorMode) {
        if self.mode.get() == next {
            self.update_toolbar();
            return;
        }
        let md = self.current_markdown();
        let was_dirty = self.dirty.get();
        self.mode.set(next);
        let _ = NotesSettings { mode: next }.save(&self.settings_path);
        self.pending_bold.set(None);
        self.pending_italic.set(None);
        self.pending_at_offset.set(None);
        self.last_insert.set(None);
        if self.current.borrow().is_some() {
            self.load_markdown_into_buffer(&md, true);
        }
        self.dirty.set(was_dirty);
        self.format_controls.set_sensitive(next == EditorMode::Rich);
        self.btn_check.set_sensitive(next == EditorMode::Rich);
        self.update_toolbar();
    }

    fn update_toolbar(self: &Rc<Self>) {
        self.updating_toolbar.set(true);
        let mode = self.mode.get();
        self.btn_markdown.set_active(mode == EditorMode::Markdown);
        self.format_controls.set_sensitive(mode == EditorMode::Rich);
        self.btn_check.set_sensitive(mode == EditorMode::Rich);
        if mode == EditorMode::Rich {
            let st = rich_editor::current_format_state(&self.buffer);
            self.btn_h1.set_active(st.heading == Some(1));
            self.btn_h2.set_active(st.heading == Some(2));
            self.btn_h3.set_active(st.heading == Some(3));
            self.btn_bullet.set_active(st.bullet);
            self.btn_number.set_active(st.number);
            self.btn_check.set_active(st.task);
            self.btn_bold.set_active(self.pending_bold.get().unwrap_or(st.bold));
            self.btn_italic.set_active(self.pending_italic.get().unwrap_or(st.italic));
        } else {
            for b in [&self.btn_h1, &self.btn_h2, &self.btn_h3, &self.btn_bold, &self.btn_italic, &self.btn_bullet, &self.btn_number, &self.btn_check] {
                b.set_active(false);
            }
        }
        self.updating_toolbar.set(false);
    }

    pub fn apply_heading(self: &Rc<Self>, level: Option<u8>) {
        if self.mode.get() != EditorMode::Rich {
            return;
        }
        rich_editor::set_heading(&self.buffer, level);
        self.update_toolbar();
    }

    pub fn apply_bold(self: &Rc<Self>) {
        if self.mode.get() != EditorMode::Rich {
            return;
        }
        if self.buffer.selection_bounds().is_some_and(|(a, b)| a < b) {
            rich_editor::toggle_inline_tag(&self.buffer, rich_editor::TAG_BOLD);
            self.pending_bold.set(None);
        } else {
            let st = rich_editor::current_format_state(&self.buffer);
            let next = !self.pending_bold.get().unwrap_or(st.bold);
            self.pending_bold.set(Some(next));
            self.pending_at_offset.set(Some(self.buffer.iter_at_mark(&self.buffer.get_insert()).offset()));
        }
        self.update_toolbar();
    }

    pub fn apply_italic(self: &Rc<Self>) {
        if self.mode.get() != EditorMode::Rich {
            return;
        }
        if self.buffer.selection_bounds().is_some_and(|(a, b)| a < b) {
            rich_editor::toggle_inline_tag(&self.buffer, rich_editor::TAG_ITALIC);
            self.pending_italic.set(None);
        } else {
            let st = rich_editor::current_format_state(&self.buffer);
            let next = !self.pending_italic.get().unwrap_or(st.italic);
            self.pending_italic.set(Some(next));
            self.pending_at_offset.set(Some(self.buffer.iter_at_mark(&self.buffer.get_insert()).offset()));
        }
        self.update_toolbar();
    }

    pub fn apply_bullet_list(self: &Rc<Self>) {
        if self.mode.get() != EditorMode::Rich {
            return;
        }
        rich_editor::toggle_bullet_list(&self.buffer);
        self.update_toolbar();
    }

    pub fn apply_numbered_list(self: &Rc<Self>) {
        if self.mode.get() != EditorMode::Rich {
            return;
        }
        rich_editor::toggle_numbered_list(&self.buffer);
        self.update_toolbar();
    }

    pub fn apply_checklist(self: &Rc<Self>) {
        if self.mode.get() != EditorMode::Rich {
            return;
        }
        rich_editor::toggle_checklist(&self.editor, &self.buffer, self.on_checkbox_toggled());
        self.update_toolbar();
    }

    pub fn apply_toggle_checkbox(self: &Rc<Self>) {
        if self.mode.get() != EditorMode::Rich {
            return;
        }
        rich_editor::toggle_current_checkbox(&self.buffer);
        self.update_toolbar();
    }

    fn load_markdown_into_buffer(self: &Rc<Self>, text: &str, cursor_start: bool) {
        self.loading.set(true);
        match self.mode.get() {
            EditorMode::Rich => {
                rich_editor::load(&self.editor, &self.buffer, text, self.on_checkbox_toggled());
            }
            EditorMode::Markdown => {
                self.buffer.set_text(text);
                markdown::apply(&self.buffer);
            }
        }
        let place = if cursor_start { self.buffer.start_iter() } else { self.buffer.end_iter() };
        self.buffer.place_cursor(&place);
        self.loading.set(false);
    }

    fn current_markdown(&self) -> String {
        match self.mode.get() {
            EditorMode::Rich => rich_editor::serialize(&self.buffer),
            EditorMode::Markdown => {
                let (start, end) = self.buffer.bounds();
                self.buffer.text(&start, &end, false).to_string()
            }
        }
    }

    // The list.

    /// Rebuild the list for the current search and select `select`.
    fn reload_list(self: &Rc<Self>, select: Option<&Path>) {
        let query = self.search.text().to_string();
        let searching = !query.trim().is_empty();
        let (all, error) = match self.notes.list() {
            Ok(all) => (all, None),
            Err(error) => (Vec::new(), Some(format!("Couldn't read the notes folder: {error}"))),
        };
        // A folder or tag that is gone (renamed outside the app) falls back to All Notes.
        let scope = self.scope.borrow().clone();
        let scope = match &scope {
            Scope::Folder(path) if !self.notes.folders().contains(path) => Scope::All,
            Scope::Tag(tag) if !all.iter().any(|n| tags_of(&n.text).contains(tag)) => Scope::All,
            _ => scope,
        };
        self.scope.replace(scope.clone());
        let shown: Vec<&Note> = all.iter().filter(|n| scope.includes(n) && (!searching || n.matches(&query))).collect();
        self.reload_folders(&all, &scope);
        self.heading.set_label(&scope.title());

        self.rebuilding.set(true);
        self.list.remove_all();
        for note in &shown {
            self.list.append(&note_row(note));
        }
        let placeholder = if searching {
            label(&format!("No notes match “{}”.", query.trim()), &["en-placeholder"])
        } else {
            label("", &["en-placeholder"])
        };
        placeholder.set_xalign(0.5);
        placeholder.set_wrap(true);
        self.list.set_placeholder(Some(&placeholder));
        self.rows.replace(shown.iter().map(|n| n.path.clone()).collect());
        if let Some(index) = select.and_then(|p| shown.iter().position(|n| n.path == p)) {
            if let Some(row) = self.list.row_at_index(index as i32) {
                self.list.select_row(Some(&row));
            }
        }
        self.rebuilding.set(false);

        let error = error.or_else(|| self.error.borrow().clone());
        match error {
            Some(error) => {
                self.count.set_label(&error);
                self.count.add_css_class("error");
                self.count.set_wrap(true);
            }
            None => {
                self.count.remove_css_class("error");
                let n = shown.len();
                self.count.set_label(&match (searching, n) {
                    (true, 1) => "1 result".into(),
                    (true, n) => format!("{n} results"),
                    (false, 1) => "1 note".into(),
                    (false, n) => format!("{n} notes"),
                });
            }
        }
        let page = if all.is_empty() {
            self.current.replace(None);
            "empty"
        } else if shown.is_empty() {
            if searching {
                "noresults"
            } else {
                "emptyfolder"
            }
        } else if self.current.borrow().is_some() {
            "editor"
        } else {
            "none"
        };
        self.stack.set_visible_child_name(page);
        self.delete_button.set_sensitive(self.current.borrow().is_some());
    }

    fn open_first_result_if_hidden(self: &Rc<Self>) {
        let visible = self.current.borrow().as_ref().is_some_and(|c| self.rows.borrow().contains(c));
        if visible || self.search.text().trim().is_empty() {
            return;
        }
        let first = self.rows.borrow().first().cloned();
        if let Some(path) = first {
            self.leave_current();
            self.open(&path);
            let current = self.current.borrow().clone();
            self.reload_list(current.as_deref());
        }
    }

    // The editor.

    fn open(self: &Rc<Self>, path: &Path) {
        let note = match self.notes.load(path) {
            Ok(note) => note,
            Err(error) => {
                self.error.replace(Some(format!("Couldn't open the note: {error}")));
                self.reload_list(None);
                return;
            }
        };
        self.pending_bold.set(None);
        self.pending_italic.set(None);
        self.pending_at_offset.set(None);
        self.last_insert.set(None);
        self.load_markdown_into_buffer(&note.text, false);
        self.dirty.set(false);
        self.loaded_at.set(Some(note.modified));
        self.date.set_label(&long_date(note.modified_unix()));
        self.current.replace(Some(note.path.clone()));
        self.stack.set_visible_child_name("editor");
        self.delete_button.set_sensitive(true);
        self.update_toolbar();
    }

    fn show_nothing(self: &Rc<Self>) {
        self.current.replace(None);
        self.loading.set(true);
        self.buffer.set_text("");
        self.loading.set(false);
        self.dirty.set(false);
        self.reload_list(None);
        self.update_toolbar();
    }

    fn schedule_save(self: &Rc<Self>) {
        if let Some(id) = self.save_timer.take() {
            id.remove();
        }
        let weak = Rc::downgrade(self);
        let id = glib::timeout_add_local_once(SAVE_AFTER, move || {
            if let Some(ui) = weak.upgrade() {
                ui.save_timer.replace(None);
                ui.save_now();
            }
        });
        self.save_timer.replace(Some(id));
    }

    /// Write the open note if it changed.
    pub fn save_now(self: &Rc<Self>) {
        if let Some(id) = self.save_timer.take() {
            id.remove();
        }
        if !self.dirty.get() {
            return;
        }
        let Some(path) = self.current.borrow().clone() else { return };
        let text = self.current_markdown();
        match self.notes.save(&path, &text) {
            Ok(saved) => {
                self.dirty.set(false);
                self.error.replace(None);
                let modified = std::fs::metadata(&saved).and_then(|m| m.modified()).ok();
                self.loaded_at.set(modified);
                if let Some(time) = modified.and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()) {
                    self.date.set_label(&long_date(time.as_secs() as i64));
                }
                self.current.replace(Some(saved.clone()));
                self.reload_list(Some(&saved));
            }
            Err(error) => {
                self.error.replace(Some(format!("Couldn't save: {error}")));
                self.reload_list(Some(&path));
            }
        }
    }

    /// Save, and drop the note if it was left empty.
    fn leave_current(self: &Rc<Self>) {
        self.save_now();
        let Some(path) = self.current.borrow().clone() else { return };
        let empty = std::fs::read_to_string(&path).map(|t| t.trim().is_empty()).unwrap_or(false);
        if empty {
            let _ = self.notes.delete(&path);
        }
        self.current.replace(None);
    }

    pub fn new_note(self: &Rc<Self>) {
        if let Some(path) = self.current.borrow().clone() {
            if self.current_markdown().trim().is_empty() && path.exists() {
                self.editor.grab_focus();
                return;
            }
        }
        self.leave_current();
        if !self.search.text().is_empty() {
            self.rebuilding.set(true);
            self.search.set_text("");
            self.rebuilding.set(false);
        }
        // A new note goes in the open folder; in a tag or a search it goes at the top.
        let folder = match &*self.scope.borrow() {
            Scope::Folder(path) => path.clone(),
            _ => String::new(),
        };
        if matches!(&*self.scope.borrow(), Scope::Tag(_)) {
            self.scope.replace(Scope::All);
        }
        match self.notes.create_in(&folder, "") {
            Ok(path) => {
                self.open(&path);
                self.reload_list(Some(&path));
                self.editor.grab_focus();
            }
            Err(error) => {
                self.error.replace(Some(format!("Couldn't make a note: {error}")));
                self.reload_list(None);
            }
        }
    }

    fn current_title(&self) -> String {
        elavo_notes_core::title_of(&self.current_markdown())
    }

    pub fn confirm_delete(self: &Rc<Self>) {
        let Some(path) = self.current.borrow().clone() else { return };
        self.save_now();
        let path = self.current.borrow().clone().unwrap_or(path);
        let body = label("The note moves to the Trash. You can put it back from the Trash in Files.", &["en-dialog-body"]);
        body.set_wrap(true);
        body.set_max_width_chars(44);
        let weak = Rc::downgrade(self);
        confirm_dialog(
            self.window.upcast_ref(),
            &format!("Delete “{}”?", self.current_title()),
            body.upcast_ref(),
            "Delete",
            true,
            move || {
                if let Some(ui) = weak.upgrade() {
                    ui.trash(&path);
                }
            },
        );
    }

    /// Move a note to the desktop Trash and open the one after it.
    pub fn trash(self: &Rc<Self>, path: &Path) {
        let index = self.rows.borrow().iter().position(|p| p == path);
        match gio::File::for_path(path).trash(None::<&gio::Cancellable>) {
            Ok(()) => {
                self.error.replace(None);
                if self.current.borrow().as_deref() == Some(path) {
                    self.current.replace(None);
                    self.dirty.set(false);
                }
                self.reload_list(None);
                let next = {
                    let rows = self.rows.borrow();
                    index.and_then(|i| rows.get(i).or_else(|| rows.last()).cloned())
                };
                match next {
                    Some(next) => {
                        self.open(&next);
                        self.reload_list(Some(&next));
                    }
                    None => self.show_nothing(),
                }
            }
            Err(error) => {
                self.error.replace(Some(format!("Couldn't move the note to the Trash: {}", error.message())));
                let current = self.current.borrow().clone();
                self.reload_list(current.as_deref());
            }
        }
    }

    pub fn rename_dialog(self: &Rc<Self>) {
        if self.current.borrow().is_none() {
            return;
        }
        self.save_now();
        let entry = gtk::Entry::builder().text(self.current_title()).activates_default(true).build();
        let hint = label("This changes the note's first line and its file name.", &["en-dialog-body"]);
        hint.set_wrap(true);
        let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).build();
        body.append(&entry);
        body.append(&hint);
        let weak = Rc::downgrade(self);
        let field = entry.clone();
        confirm_dialog(self.window.upcast_ref(), "Rename Note", body.upcast_ref(), "Rename", false, move || {
            if let Some(ui) = weak.upgrade() {
                ui.rename_current(field.text().trim());
            }
        });
        entry.grab_focus();
        entry.select_region(0, -1);
    }
}

impl Ui {
    fn alert(&self, message: &str, detail: &str) {
        gtk::AlertDialog::builder().message(message).detail(detail).modal(true).build().show(Some(&self.window));
    }

    /// The open note's Markdown and title, saved first, or `None` when no
    /// note is open.
    fn shareable(self: &Rc<Self>) -> Option<(String, String)> {
        self.current.borrow().as_ref()?;
        self.save_now();
        let markdown = self.current_markdown();
        Some((elavo_notes_core::title_of(&markdown), markdown))
    }

    /// Send with LocalSend…: Elavo Files owns LocalSend, so Notes hands it
    /// the note and Files shows its own device picker.
    pub fn share_localsend(self: &Rc<Self>) {
        let Some((title, markdown)) = self.shareable() else { return };
        let path = match crate::share::stage(&title, &markdown) {
            Ok(path) => path,
            Err(error) => return self.alert("Couldn't prepare the note", &error),
        };
        let weak = Rc::downgrade(self);
        crate::share::send_with_localsend(&path, move |result| {
            if let (Err(error), Some(ui)) = (result, weak.upgrade()) {
                ui.alert("Couldn't send with LocalSend", &error);
            }
        });
    }

    /// Email Note…: a message with the note as its body, in the default mail app.
    pub fn share_email(self: &Rc<Self>) {
        let Some((title, markdown)) = self.shareable() else { return };
        let uri = crate::share::mailto_uri(&title, &markdown);
        let weak = Rc::downgrade(self);
        gtk::UriLauncher::new(&uri).launch(Some(&self.window), gio::Cancellable::NONE, move |result| {
            if let (Err(error), Some(ui)) = (result, weak.upgrade()) {
                ui.alert("Couldn't start an email", &error.to_string());
            }
        });
    }

    /// Export…: save the note as Markdown, plain text or PDF.
    pub fn export_dialog(self: &Rc<Self>) {
        let Some((title, markdown)) = self.shareable() else { return };
        let markdown_filter = gtk::FileFilter::new();
        markdown_filter.set_name(Some("Markdown (.md)"));
        markdown_filter.add_suffix("md");
        let text_filter = gtk::FileFilter::new();
        text_filter.set_name(Some("Plain text (.txt)"));
        text_filter.add_suffix("txt");
        let pdf_filter = gtk::FileFilter::new();
        pdf_filter.set_name(Some("PDF (.pdf)"));
        pdf_filter.add_suffix("pdf");
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&markdown_filter);
        filters.append(&text_filter);
        filters.append(&pdf_filter);
        let dialog = gtk::FileDialog::builder()
            .title("Export Note")
            .accept_label("Export")
            .initial_name(format!("{}.md", crate::share::file_stem(&title)))
            .filters(&filters)
            .default_filter(&markdown_filter)
            .modal(true)
            .build();
        let weak = Rc::downgrade(self);
        dialog.save(Some(&self.window), gio::Cancellable::NONE, move |result| {
            let (Some(ui), Ok(file)) = (weak.upgrade(), result) else { return };
            let Some(path) = file.path() else { return };
            if let Err(error) = crate::share::export(&path, &title, &markdown, Some(ui.window.upcast_ref())) {
                ui.alert("Couldn't export the note", &error);
            }
        });
    }
}

impl Ui {
    /// The right-click menu for a note: Rename…, Move to, Delete….
    fn note_menu(&self) -> gio::Menu {
        let menu = gio::Menu::new();
        menu.append(Some("Rename…"), Some("win.rename-note"));
        let move_to = gio::Menu::new();
        let here = self.current.borrow().as_ref().map(|p| self.notes.folder_of(p)).unwrap_or_default();
        let mut targets = vec![(String::new(), "Notes".to_string())];
        for folder in self.notes.folders() {
            let depth = folder.matches('/').count();
            let name = folder.rsplit('/').next().unwrap_or(&folder);
            targets.push((folder.clone(), format!("{}{name}", "  ".repeat(depth))));
        }
        for (folder, name) in targets.into_iter().filter(|(f, _)| *f != here) {
            let item = gio::MenuItem::new(Some(&name), None);
            item.set_action_and_target_value(Some("win.move-note"), Some(&folder.to_variant()));
            move_to.append_item(&item);
        }
        if move_to.n_items() > 0 {
            menu.append_submenu(Some("Move to"), &move_to);
        }
        menu.append(Some("Delete…"), Some("win.delete-note"));
        menu
    }

    /// Show another folder or tag.
    fn set_scope(self: &Rc<Self>, scope: Scope) {
        if *self.scope.borrow() == scope {
            return;
        }
        self.save_now();
        self.scope.replace(scope);
        let current = self.current.borrow().clone();
        self.reload_list(current.as_deref());
        let visible = current.as_ref().is_some_and(|c| self.rows.borrow().contains(c));
        if !visible {
            self.leave_current();
            let first = self.rows.borrow().first().cloned();
            match first {
                Some(path) => {
                    self.open(&path);
                    self.reload_list(Some(&path));
                }
                None => self.reload_list(None),
            }
        }
    }

    /// Rebuild the folder sidebar: the places notes are kept, then the tags.
    fn reload_folders(&self, all: &[Note], scope: &Scope) {
        let heading = |text: &str| {
            gtk::ListBoxRow::builder().selectable(false).activatable(false).child(&label(text, &["en-folder-heading"])).build()
        };
        let item = |icon: &str, name: &str, count: usize, depth: usize, icon_class: &str| {
            let line = gtk::Box::builder().spacing(8).margin_start(depth as i32 * 16).build();
            line.append(&gtk::Image::builder().icon_name(icon).css_classes([icon_class]).build());
            let text = label(name, &["en-folder-name"]);
            text.set_hexpand(true);
            text.set_ellipsize(gtk::pango::EllipsizeMode::End);
            line.append(&text);
            line.append(&label(&count.to_string(), &["en-folder-count"]));
            gtk::ListBoxRow::builder().child(&line).build()
        };
        let mut rows: Vec<(gtk::ListBoxRow, Option<Scope>)> = vec![(heading("On This Computer"), None)];
        rows.push((item("folder-symbolic", "All Notes", all.len(), 0, "en-folder-icon"), Some(Scope::All)));
        rows.push((item("folder-symbolic", "Notes", all.iter().filter(|n| n.folder.is_empty()).count(), 0, "en-folder-icon"), Some(Scope::Top)));
        for folder in self.notes.folders() {
            let depth = folder.matches('/').count();
            let name = folder.rsplit('/').next().unwrap_or(&folder).to_string();
            let count = all.iter().filter(|n| n.folder == folder).count();
            rows.push((item("folder-symbolic", &name, count, depth + 1, "en-folder-icon"), Some(Scope::Folder(folder))));
        }
        let mut tags: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
        for note in all {
            for tag in tags_of(&note.text) {
                *tags.entry(tag).or_default() += 1;
            }
        }
        if !tags.is_empty() {
            rows.push((heading("Tags"), None));
            for (tag, count) in tags {
                rows.push((item("tag-symbolic", &format!("#{tag}"), count, 0, "en-tag-icon"), Some(Scope::Tag(tag))));
            }
        }

        self.rebuilding.set(true);
        self.folder_list.remove_all();
        let mut scopes = Vec::new();
        for (row, row_scope) in rows {
            self.folder_list.append(&row);
            if row_scope.as_ref() == Some(scope) {
                self.folder_list.select_row(Some(&row));
            }
            scopes.push(row_scope);
        }
        self.scopes.replace(scopes);
        self.rebuilding.set(false);
    }

    /// Move the open note into `folder` (`""` for the top).
    fn move_current(self: &Rc<Self>, folder: &str) {
        let Some(path) = self.current.borrow().clone() else { return };
        self.save_now();
        let path = self.current.borrow().clone().unwrap_or(path);
        match self.notes.move_note(&path, folder) {
            Ok(moved) => {
                self.error.replace(None);
                self.current.replace(Some(moved.clone()));
                let current = Some(moved.clone());
                self.reload_list(current.as_deref());
                if !self.rows.borrow().contains(&moved) {
                    // The folder being looked at no longer holds it.
                    let first = self.rows.borrow().first().cloned();
                    self.current.replace(None);
                    match first {
                        Some(next) => {
                            self.open(&next);
                            self.reload_list(Some(&next));
                        }
                        None => self.show_nothing(),
                    }
                }
            }
            Err(error) => {
                self.error.replace(Some(format!("Couldn't move the note: {error}")));
                self.reload_list(Some(&path));
            }
        }
    }

    pub fn new_folder_dialog(self: &Rc<Self>) {
        let entry = gtk::Entry::builder().placeholder_text("Folder name").activates_default(true).build();
        let inside = match &*self.scope.borrow() {
            Scope::Folder(path) => Some(path.clone()),
            _ => None,
        };
        let hint = label(
            &match &inside {
                Some(path) => format!("The folder is made inside “{}”.", path.rsplit('/').next().unwrap_or(path)),
                None => "Folders are kept inside the notes folder.".to_string(),
            },
            &["en-dialog-body"],
        );
        hint.set_wrap(true);
        let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).build();
        body.append(&entry);
        body.append(&hint);
        let weak = Rc::downgrade(self);
        let field = entry.clone();
        confirm_dialog(self.window.upcast_ref(), "New Folder", body.upcast_ref(), "Create", false, move || {
            let Some(ui) = weak.upgrade() else { return };
            let name = field.text().trim().to_string();
            if name.is_empty() {
                return;
            }
            match ui.notes.create_folder(inside.as_deref().unwrap_or(""), &name) {
                Ok(path) => {
                    ui.error.replace(None);
                    ui.set_scope(Scope::Folder(path));
                    ui.reload_list(ui.current.borrow().clone().as_deref());
                }
                Err(error) => {
                    ui.error.replace(Some(format!("Couldn't make the folder: {error}")));
                    ui.reload_list(ui.current.borrow().clone().as_deref());
                }
            }
        });
        entry.grab_focus();
    }

    /// Retitle the open note (its first line and file name).
    pub fn rename_current(self: &Rc<Self>, title: &str) {
        let Some(path) = self.current.borrow().clone() else { return };
        if title.trim().is_empty() {
            return;
        }
        self.save_now();
        let path = self.current.borrow().clone().unwrap_or(path);
        match self.notes.rename(&path, title) {
            Ok(renamed) => {
                self.error.replace(None);
                self.open(&renamed);
                self.reload_list(Some(&renamed));
            }
            Err(error) => {
                self.error.replace(Some(format!("Couldn't rename: {error}")));
                self.reload_list(Some(&path));
            }
        }
    }
}

fn note_row(note: &Note) -> gtk::ListBoxRow {
    // Centered in the row, so the padding above and below the text matches.
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(3).valign(gtk::Align::Center).vexpand(true).build();
    let title = label(&note.title, &["en-title"]);
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    column.append(&title);
    let line = gtk::Box::builder().spacing(8).build();
    line.append(&label(&list_date(note.modified_unix()), &["en-date"]));
    let snippet = label(if note.snippet.is_empty() { "No additional text" } else { &note.snippet }, &["en-snippet"]);
    snippet.set_ellipsize(gtk::pango::EllipsizeMode::End);
    snippet.set_hexpand(true);
    line.append(&snippet);
    column.append(&line);
    let place = gtk::Box::builder().spacing(5).build();
    place.append(&gtk::Image::builder().icon_name("folder-symbolic").pixel_size(12).css_classes(["en-row-folder"]).build());
    let folder = if note.folder.is_empty() { "Notes" } else { note.folder.rsplit('/').next().unwrap_or("Notes") };
    place.append(&label(folder, &["en-snippet"]));
    column.append(&place);
    // The month heading above it; the list's header function reads this.
    gtk::ListBoxRow::builder().child(&column).name(month_heading(note.modified_unix())).build()
}

fn empty_page(icon: &str, title: &str, body: &str, with_button: bool) -> gtk::Box {
    let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(10).valign(gtk::Align::Center).halign(gtk::Align::Center).build();
    page.append(&gtk::Image::builder().icon_name(icon).pixel_size(64).css_classes(["dim-label"]).build());
    let t = label(title, &["en-empty-title"]);
    t.set_xalign(0.5);
    page.append(&t);
    let b = label(body, &["en-empty-body"]);
    b.set_xalign(0.5);
    page.append(&b);
    if with_button {
        page.append(&gtk::Button::builder().label("New Note").action_name("win.new-note").halign(gtk::Align::Center).margin_top(6).css_classes(["suggested-action", "pill"]).build());
    }
    page
}

/// Drives the real window: rich editing, checkbox toggling, formatting,
/// mode switching & persistence, autosave and renaming by title, dropping an
/// empty note, rename, Trash and search. It needs a display, so it is
/// ignored by default; run it only in a nested headless compositor:
///
/// ```text
/// WAYLAND_DISPLAY=<nested socket> XDG_DATA_HOME=/tmp/scratch/data \
///   cargo test -p elavo-notes -- --ignored --test-threads=1
/// ```
#[cfg(test)]
mod gui_tests {
    use super::*;
    use std::time::Instant;

    fn pump_for(duration: Duration) {
        let context = glib::MainContext::default();
        let end = Instant::now() + duration;
        while Instant::now() < end {
            while context.iteration(false) {}
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut n: Vec<String> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        n.sort();
        n
    }

    #[test]
    #[ignore = "needs a nested Wayland display"]
    fn the_window_saves_renames_trashes_and_searches() {
        let display = std::env::var("WAYLAND_DISPLAY").unwrap_or_default();
        assert!(!display.is_empty() && display != "wayland-0", "run only on a nested compositor, not {display:?}");
        let data = PathBuf::from(std::env::var("XDG_DATA_HOME").expect("set XDG_DATA_HOME to a scratch folder"));
        assert!(data.starts_with("/tmp") || data.to_string_lossy().contains("guitest"), "XDG_DATA_HOME must be a scratch folder: under /tmp, or with guitest in its name");
        let dir = data.join("elavo/notes-gui-test");
        let settings_path = data.join("elavo/notes-settings.toml");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_file(&settings_path);
        let notes = Notes::open(&dir).unwrap();
        let older = notes.create("Older\nfirst").unwrap();
        let file = std::fs::File::options().write(true).open(&older).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(3600)).unwrap();
        let rich_md = "# Newest\n\n## Plan\n- [ ] pack tent\n- [x] book site\n- **rain** shell\n1. drive *south*\n\n```sh\necho hi\n```\n";
        notes.create(rich_md).unwrap();

        gtk::init().unwrap();
        let app = gtk::Application::builder().application_id("io.elavo.Notes.GuiTest").flags(gio::ApplicationFlags::NON_UNIQUE).build();
        app.register(None::<&gio::Cancellable>).unwrap();
        let ui = Ui::build_with_settings(&app, notes.clone(), Options::default(), settings_path.clone());
        ui.window.present();
        pump_for(Duration::from_millis(300));

        // Starts in Rich mode by default on the newest note.
        assert_eq!(ui.mode.get(), EditorMode::Rich);
        assert_eq!(ui.current.borrow().as_ref().unwrap().file_name().unwrap(), "Newest.md");
        assert_eq!(ui.stack.visible_child_name().unwrap(), "editor");
        assert!(ui.format_controls.is_sensitive());

        // Rich buffer hides `#`, `- [ ]`, `**`, `*` and anchors CheckButtons.
        let (s, e) = ui.buffer.bounds();
        let shown_text = ui.buffer.text(&s, &e, false);
        assert!(!shown_text.contains("# "), "heading hashes hidden: {shown_text:?}");
        assert!(!shown_text.contains("**"), "bold markers hidden: {shown_text:?}");
        assert!(shown_text.contains("• rain shell"), "bullet rendered as dot: {shown_text:?}");
        assert!(ui.buffer.iter_at_line(3).unwrap().child_anchor().is_some(), "checkbox anchored on line 3");
        assert_eq!(ui.current_markdown(), rich_md, "rich buffer round-trips identically");

        // Toggling a checkbox updates Markdown and autosaves.
        let cb = ui.buffer.iter_at_line(3).unwrap().child_anchor().unwrap().widgets().into_iter().find_map(|w| w.downcast::<gtk::CheckButton>().ok()).unwrap();
        assert!(!cb.is_active());
        cb.set_active(true);
        pump_for(SAVE_AFTER + Duration::from_millis(400));
        let disk_after_toggle = std::fs::read_to_string(dir.join("Newest.md")).unwrap();
        assert!(disk_after_toggle.contains("- [x] pack tent"), "toggled checkbox saved: {disk_after_toggle:?}");
        assert!(disk_after_toggle.contains("```sh\necho hi\n```"), "unsupported code fence preserved");

        // Switching to Markdown mode persists settings and shows raw source;
        // switching back restores Rich mode.
        ui.set_mode(EditorMode::Markdown);
        pump_for(Duration::from_millis(50));
        assert_eq!(NotesSettings::load(&settings_path).unwrap().mode, EditorMode::Markdown);
        assert!(!ui.format_controls.is_sensitive());
        let (s, e) = ui.buffer.bounds();
        assert_eq!(ui.buffer.text(&s, &e, false), disk_after_toggle);

        // New instance respects persisted Markdown mode.
        let ui2 = Ui::build_with_settings(&app, notes.clone(), Options::default(), settings_path.clone());
        assert_eq!(ui2.mode.get(), EditorMode::Markdown);
        ui2.window.close();

        // Switch first window back to Rich mode for remaining formatting/list tests.
        ui.set_mode(EditorMode::Rich);
        assert_eq!(NotesSettings::load(&settings_path).unwrap().mode, EditorMode::Rich);

        // A new note formatted via UI commands saves clean Markdown under its title.
        ui.new_note();
        assert!(dir.join("New Note.md").exists());
        ui.buffer.set_text("Packing list\nsocks\nrain shell");
        ui.buffer.place_cursor(&ui.buffer.iter_at_line(0).unwrap());
        ui.apply_heading(Some(1));
        ui.buffer.place_cursor(&ui.buffer.iter_at_line(1).unwrap());
        ui.apply_bullet_list();
        let line2_start = ui.buffer.iter_at_line(2).unwrap();
        let mut line2_end = line2_start;
        line2_end.forward_chars(4);
        ui.buffer.select_range(&line2_start, &line2_end);
        ui.apply_bold();
        ui.apply_bullet_list();
        pump_for(SAVE_AFTER + Duration::from_millis(400));
        assert_eq!(names(&dir), ["Newest.md", "Older.md", "Packing list.md"]);
        assert_eq!(std::fs::read_to_string(dir.join("Packing list.md")).unwrap(), "# Packing list\n- socks\n- **rain** shell");
        assert_eq!(ui.rows.borrow()[0].file_name().unwrap(), "Packing list.md", "newest first");
        assert_eq!(ui.count.label(), "3 notes");

        // An empty new note disappears when you move on.
        ui.new_note();
        assert!(dir.join("New Note.md").exists());
        let row = ui.list.row_at_index(2).unwrap();
        ui.list.select_row(Some(&row));
        pump_for(Duration::from_millis(100));
        assert!(!dir.join("New Note.md").exists());

        // Rename changes the first line and the file.
        let packing = dir.join("Packing list.md");
        ui.open(&packing);
        ui.rename_current("Trip packing");
        assert!(dir.join("Trip packing.md").exists() && !packing.exists());
        assert!(ui.current_markdown().starts_with("# Trip packing\n- socks"));

        // Search filters the list; nothing found shows No Results.
        ui.search.set_text("socks");
        pump_for(Duration::from_millis(600));
        assert_eq!(ui.rows.borrow().len(), 1);
        assert_eq!(ui.count.label(), "1 result");
        ui.search.set_text("zeppelin");
        pump_for(Duration::from_millis(600));
        assert_eq!(ui.stack.visible_child_name().unwrap(), "noresults");
        ui.search.set_text("");
        pump_for(Duration::from_millis(600));
        assert_eq!(ui.rows.borrow().len(), 3);
        assert_eq!(ui.stack.visible_child_name().unwrap(), "editor");

        // Delete moves the file to the desktop Trash in XDG_DATA_HOME.
        let trip = dir.join("Trip packing.md");
        ui.trash(&trip);
        assert!(!trip.exists());
        assert!(data.join("Trash/files/Trip packing.md").exists(), "in the Trash, not gone");
        assert_eq!(ui.rows.borrow().len(), 2);
        assert!(ui.current.borrow().is_some(), "the next note opens");

        ui.window.close();
        pump_for(Duration::from_millis(100));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_file(&settings_path);
    }

    #[test]
    #[ignore = "needs a nested Wayland display"]
    fn folders_start_collapsed_and_filter_the_list() {
        let display = std::env::var("WAYLAND_DISPLAY").unwrap_or_default();
        assert!(!display.is_empty() && display != "wayland-0", "run only on a nested compositor, not {display:?}");
        let data = PathBuf::from(std::env::var("XDG_DATA_HOME").expect("set XDG_DATA_HOME to a scratch folder"));
        assert!(data.starts_with("/tmp") || data.to_string_lossy().contains("guitest"), "XDG_DATA_HOME must be a scratch folder: under /tmp, or with guitest in its name");
        let dir = data.join("elavo/notes-gui-folders");
        let settings_path = data.join("elavo/notes-settings-folders.toml");
        let _ = std::fs::remove_dir_all(&dir);
        let notes = Notes::open(&dir).unwrap();
        notes.create("Top note\nplain #errands").unwrap();
        notes.create_in("Home", "# Wall repair\n- [ ] sand\n- [x] fill\n\n#home\n").unwrap();

        gtk::init().unwrap();
        let app = gtk::Application::builder().application_id("io.elavo.Notes.GuiFolders").flags(gio::ApplicationFlags::NON_UNIQUE).build();
        app.register(None::<&gio::Cancellable>).unwrap();
        let ui = Ui::build_with_settings(&app, notes.clone(), Options::default(), settings_path);
        ui.window.present();
        pump_for(Duration::from_millis(300));

        // The folder sidebar is closed until the title bar button opens it.
        assert!(!ui.folder_revealer.reveals_child());
        assert!(!ui.sidebar_toggle.is_active());
        ui.sidebar_toggle.set_active(true);
        assert!(ui.folder_revealer.reveals_child());
        ui.sidebar_toggle.set_active(false);
        assert!(!ui.folder_revealer.reveals_child());

        assert_eq!(ui.rows.borrow().len(), 2);
        assert_eq!(ui.count.label(), "2 notes");
        assert_eq!(ui.heading.label(), "All Notes");

        // Choosing a folder shows only its notes; a tag works the same way.
        ui.set_scope(Scope::Folder("Home".into()));
        assert_eq!(ui.rows.borrow().len(), 1);
        assert_eq!(ui.heading.label(), "Home");
        assert_eq!(ui.count.label(), "1 note");
        assert_eq!(ui.current.borrow().as_ref().unwrap().file_name().unwrap(), "Wall repair.md");
        ui.set_scope(Scope::Tag("errands".into()));
        assert_eq!(ui.rows.borrow().len(), 1);
        assert_eq!(ui.rows.borrow()[0].file_name().unwrap(), "Top note.md");
        ui.set_scope(Scope::All);

        // Clicking a checklist circle toggles it and saves.
        ui.open(&dir.join("Home/Wall repair.md"));
        let cb = ui.buffer.iter_at_line(1).unwrap().child_anchor().unwrap().widgets().into_iter().find_map(|w| w.downcast::<gtk::CheckButton>().ok()).unwrap();
        assert!(!cb.is_active());
        cb.activate();
        pump_for(SAVE_AFTER + Duration::from_millis(400));
        assert!(std::fs::read_to_string(dir.join("Home/Wall repair.md")).unwrap().contains("- [x] sand"));

        // Moving a note to another folder.
        ui.open(&dir.join("Top note.md"));
        ui.move_current("Home");
        assert!(dir.join("Home/Top note.md").exists() && !dir.join("Top note.md").exists());
        assert_eq!(ui.notes.list().unwrap().iter().filter(|n| n.folder == "Home").count(), 2);

        ui.window.close();
        pump_for(Duration::from_millis(100));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
