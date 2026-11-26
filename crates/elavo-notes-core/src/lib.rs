//! Local note storage for Elavo Notes, without GTK.
//!
//! Each note is one Markdown file in `$XDG_DATA_HOME/elavo/notes/`
//! (`ELAVO_NOTES_DIR` overrides it). The files are the only store, so a
//! backup of the home directory keeps readable documents. As in macOS
//! Notes, a note's title is its first line, and the file is named after
//! the title (`Grocery list.md`, `Grocery list 2.md` for a second one).
//! The modification time is the note's date. Saves write a hidden
//! temporary file and rename it over the note, so a crash never leaves
//! half a note. Hidden files and anything that isn't `.md` are ignored.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub mod rich;
pub mod settings;

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// What an empty note is called.
pub const UNTITLED: &str = "New Note";
const EXTENSION: &str = "md";
const MAX_STEM: usize = 60;
/// How many folders deep notes are looked for.
const MAX_DEPTH: usize = 3;

/// `$ELAVO_NOTES_DIR`, else `$XDG_DATA_HOME/elavo/notes`, else
/// `~/.local/share/elavo/notes`.
pub fn default_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("ELAVO_NOTES_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(dir);
    }
    let data = std::env::var_os("XDG_DATA_HOME")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share"));
    data.join("elavo").join("notes")
}

/// One note as the list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub path: PathBuf,
    pub title: String,
    pub snippet: String,
    pub modified: SystemTime,
    pub text: String,
    /// The folder the note is in, relative to the notes directory with `/`
    /// between levels. Empty for a note directly in the notes directory.
    pub folder: String,
}

impl Note {
    /// Every word of `query` appears in the note, ignoring case.
    pub fn matches(&self, query: &str) -> bool {
        let haystack = format!("{}\n{}", self.title, self.text).to_lowercase();
        query.split_whitespace().all(|word| haystack.contains(&word.to_lowercase()))
    }

    /// Seconds since 1970, for display.
    pub fn modified_unix(&self) -> i64 {
        self.modified.duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
    }
}

/// The `#tags` in a note, lowercase, each once, in order of appearance.
/// A tag starts a word, `#` is followed at once by a letter, digit or `_`,
/// and it runs through letters, digits, `_` and `-`. `# Heading` and `#`
/// inside a word (`C#`, a URL fragment) are not tags.
pub fn tags_of(text: &str) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    let mut in_fence = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let chars: Vec<char> = line.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let starts_word = i == 0 || chars[i - 1].is_whitespace() || matches!(chars[i - 1], '(' | '[');
            if chars[i] == '#' && starts_word && chars.get(i + 1).is_some_and(|c| c.is_alphanumeric() || *c == '_') {
                let mut j = i + 1;
                while j < chars.len() && (chars[j].is_alphanumeric() || matches!(chars[j], '_' | '-')) {
                    j += 1;
                }
                let tag: String = chars[i + 1..j].iter().collect::<String>().trim_end_matches('-').to_lowercase();
                if !tag.is_empty() && !tag.chars().all(|c| c.is_ascii_digit()) && !tags.contains(&tag) {
                    tags.push(tag);
                }
                i = j;
            } else {
                i += 1;
            }
        }
    }
    tags
}

/// The first non-empty line without Markdown heading marks, or
/// [`UNTITLED`].
pub fn title_of(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let title = line.trim_start_matches('#').trim();
    if title.is_empty() {
        UNTITLED.to_string()
    } else {
        title.chars().take(120).collect()
    }
}

/// The text after the title line, flattened for the list.
pub fn snippet_of(text: &str) -> String {
    let mut lines = text.lines().map(str::trim).skip_while(|l| l.is_empty());
    lines.next();
    let words: Vec<String> = lines
        .map(|l| {
            let l = l.trim_start_matches(['#', '>', ' ']);
            let l = l.strip_prefix("- [ ] ").or_else(|| l.strip_prefix("- [x] ")).unwrap_or(l);
            let l = l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")).unwrap_or(l);
            l.replace("**", "").replace('`', "")
        })
        .filter(|l| !l.is_empty() && l != "```")
        .collect();
    let joined = words.join(" ");
    if joined.chars().count() > 120 {
        joined.chars().take(120).collect::<String>() + "…"
    } else {
        joined
    }
}

/// A file name (without `.md`) for a title: no path separators or
/// characters other systems refuse, no leading dots, at most 60 characters.
pub fn file_stem_for(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { ' ' } else { c })
        .collect();
    let mut stem = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    stem = stem.trim_matches(|c: char| c == '.' || c.is_whitespace()).to_string();
    if stem.chars().count() > MAX_STEM {
        stem = stem.chars().take(MAX_STEM).collect::<String>().trim_end().to_string();
    }
    if stem.is_empty() {
        UNTITLED.to_string()
    } else {
        stem
    }
}

/// Replace the title line of `text` with `title`, keeping a `#` heading
/// mark if it had one.
pub fn retitle(text: &str, title: &str) -> String {
    let title = title.trim();
    let mut lines: Vec<&str> = text.lines().collect();
    match lines.iter().position(|l| !l.trim().is_empty()) {
        Some(index) => {
            let old = lines[index].trim_start();
            let hashes: String = old.chars().take_while(|c| *c == '#').collect();
            let new = if hashes.is_empty() { title.to_string() } else { format!("{hashes} {title}") };
            let mut out: Vec<String> = lines.drain(..).map(str::to_string).collect();
            out[index] = new;
            let mut joined = out.join("\n");
            if text.ends_with('\n') {
                joined.push('\n');
            }
            joined
        }
        None => format!("{title}\n{text}"),
    }
}

/// A notes directory.
#[derive(Clone, Debug)]
pub struct Notes {
    dir: PathBuf,
}

impl Notes {
    /// Open (and create) a notes directory.
    pub fn open(dir: impl Into<PathBuf>) -> io::Result<Notes> {
        let dir = dir.into();
        fs::create_dir_all(&dir)?;
        Ok(Notes { dir })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn is_note(path: &Path) -> bool {
        let hidden = path.file_name().and_then(|n| n.to_str()).is_none_or(|n| n.starts_with('.'));
        !hidden && path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION)) && path.is_file()
    }

    /// Read one note.
    pub fn load(&self, path: &Path) -> io::Result<Note> {
        let bytes = fs::read(path)?;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let modified = fs::metadata(path)?.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        let folder = self.folder_of(path);
        Ok(Note { path: path.to_path_buf(), title: title_of(&text), snippet: snippet_of(&text), modified, text, folder })
    }

    /// The folder (relative, `/`-separated) a note path is in.
    pub fn folder_of(&self, path: &Path) -> String {
        path.parent()
            .and_then(|parent| parent.strip_prefix(&self.dir).ok())
            .map(|rel| rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/"))
            .unwrap_or_default()
    }

    /// The directory for a relative folder name (`""` is the notes
    /// directory). Refuses anything that could leave it.
    fn folder_dir(&self, folder: &str) -> io::Result<PathBuf> {
        let mut dir = self.dir.clone();
        for part in folder.split('/').filter(|p| !p.is_empty()) {
            if part == ".." || part == "." || part.starts_with('.') || part.contains(['\\', '\0']) {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a folder in this notes directory"));
            }
            dir.push(part);
        }
        Ok(dir)
    }

    /// Every folder under the notes directory, parents before their
    /// children, at most [`MAX_DEPTH`] levels deep.
    pub fn folders(&self) -> Vec<String> {
        fn walk(dir: &Path, rel: &str, depth: usize, out: &mut Vec<String>) {
            if depth >= MAX_DEPTH {
                return;
            }
            let Ok(entries) = fs::read_dir(dir) else { return };
            let mut names: Vec<String> = entries
                .filter_map(Result::ok)
                .filter(|e| e.path().is_dir())
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| !n.starts_with('.'))
                .collect();
            names.sort_by_key(|n| n.to_lowercase());
            for name in names {
                let path = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
                out.push(path.clone());
                walk(&dir.join(&name), &path, depth + 1, out);
            }
        }
        let mut out = Vec::new();
        walk(&self.dir, "", 0, &mut out);
        out
    }

    /// Make a folder inside `parent` (`""` for the top) and return its
    /// relative name.
    pub fn create_folder(&self, parent: &str, name: &str) -> io::Result<String> {
        let name = file_stem_for(name);
        let rel = if parent.is_empty() { name } else { format!("{parent}/{name}") };
        if rel.split('/').count() > MAX_DEPTH {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "folders are nested too deeply"));
        }
        fs::create_dir_all(self.folder_dir(&rel)?)?;
        Ok(rel)
    }

    /// Move a note into `folder` (`""` for the top) and return its new path.
    pub fn move_note(&self, path: &Path, folder: &str) -> io::Result<PathBuf> {
        let dir = self.folder_dir(folder)?;
        if path.parent() == Some(dir.as_path()) {
            return Ok(path.to_path_buf());
        }
        fs::create_dir_all(&dir)?;
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or(UNTITLED);
        let target = Self::free_path_in(&dir, stem, None);
        fs::rename(path, &target)?;
        Ok(target)
    }

    /// Every note, in the notes directory and its folders, newest first.
    pub fn list(&self) -> io::Result<Vec<Note>> {
        let mut notes = Vec::new();
        let mut dirs = vec![self.dir.clone()];
        for folder in self.folders() {
            dirs.push(self.dir.join(folder));
        }
        for (index, dir) in dirs.iter().enumerate() {
            let entries = match fs::read_dir(dir) {
                Ok(entries) => entries,
                // The top directory must be readable; a folder that vanished is skipped.
                Err(error) if index == 0 => return Err(error),
                Err(_) => continue,
            };
            for entry in entries {
                let path = entry?.path();
                if Self::is_note(&path) {
                    if let Ok(note) = self.load(&path) {
                        notes.push(note);
                    }
                }
            }
        }
        notes.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())));
        Ok(notes)
    }

    /// The notes matching a search, newest first. An empty query matches all.
    pub fn search(&self, query: &str) -> io::Result<Vec<Note>> {
        Ok(self.list()?.into_iter().filter(|n| n.matches(query)).collect())
    }

    /// A free path for `stem`: `stem.md`, else `stem 2.md`, `stem 3.md`…
    /// `current` counts as free (a note keeping its own name).
    fn free_path(&self, stem: &str, current: Option<&Path>) -> PathBuf {
        let dir = current.and_then(Path::parent).unwrap_or(&self.dir);
        Self::free_path_in(dir, stem, current)
    }

    fn free_path_in(dir: &Path, stem: &str, current: Option<&Path>) -> PathBuf {
        for n in 1.. {
            let name = if n == 1 { format!("{stem}.{EXTENSION}") } else { format!("{stem} {n}.{EXTENSION}") };
            let path = dir.join(name);
            if Some(path.as_path()) == current {
                return path;
            }
            // Compare case-insensitively too, for case-insensitive disks.
            let taken = path.exists()
                && current.is_none_or(|c| !c.file_name().zip(path.file_name()).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b)));
            if !taken {
                return path;
            }
        }
        unreachable!()
    }

    fn write_atomic(&self, path: &Path, text: &str) -> io::Result<()> {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("note");
        let temp = path.parent().unwrap_or(&self.dir).join(format!(".{name}.saving"));
        {
            let mut file = fs::File::create(&temp)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
        }
        fs::rename(&temp, path)
    }

    /// Make a note and return its path.
    pub fn create(&self, text: &str) -> io::Result<PathBuf> {
        self.create_in("", text)
    }

    /// Make a note in a folder (`""` for the top) and return its path.
    pub fn create_in(&self, folder: &str, text: &str) -> io::Result<PathBuf> {
        let dir = self.folder_dir(folder)?;
        fs::create_dir_all(&dir)?;
        let path = Self::free_path_in(&dir, &file_stem_for(&title_of(text)), None);
        self.write_atomic(&path, text)?;
        Ok(path)
    }

    /// Save a note's text. When the title changed, the file is renamed to
    /// match; the returned path is where the note now is.
    pub fn save(&self, path: &Path, text: &str) -> io::Result<PathBuf> {
        let wanted = file_stem_for(&title_of(text));
        let current_stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        let keeps_name = current_stem == wanted || numbered(current_stem).is_some_and(|base| base == wanted);
        let target = if keeps_name || !path.exists() { path.to_path_buf() } else { self.free_path(&wanted, Some(path)) };
        self.write_atomic(path, text)?;
        if target != path {
            fs::rename(path, &target)?;
        }
        Ok(target)
    }

    /// Give a note a new title (its first line) and file name.
    pub fn rename(&self, path: &Path, title: &str) -> io::Result<PathBuf> {
        let text = fs::read_to_string(path)?;
        self.save(path, &retitle(&text, title))
    }

    /// Delete a note for good. (The app moves notes to the desktop Trash
    /// instead; this is for when that is not possible and the person agreed.)
    pub fn delete(&self, path: &Path) -> io::Result<()> {
        if !path.starts_with(&self.dir) || path.components().any(|c| c.as_os_str() == "..") {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a note in this folder"));
        }
        fs::remove_file(path)
    }
}

/// `Title 3` → `Title` (the name a second or third note with a title gets).
fn numbered(stem: &str) -> Option<&str> {
    let (base, number) = stem.rsplit_once(' ')?;
    (number.parse::<u32>().is_ok_and(|n| n >= 2)).then_some(base)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn names(notes: &Notes) -> Vec<String> {
        let mut n: Vec<String> = fs::read_dir(notes.dir()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        n.sort();
        n
    }

    fn touch(path: &Path, seconds_ago: u64) {
        let file = fs::File::options().write(true).open(path).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(seconds_ago)).unwrap();
    }

    #[test]
    fn titles_and_snippets_come_from_the_text() {
        assert_eq!(title_of("\n\n# Grocery list\n- eggs\n- **oat** milk\n"), "Grocery list");
        assert_eq!(title_of("   \n"), UNTITLED);
        assert_eq!(snippet_of("# Grocery list\n- eggs\n- **oat** milk\n- [ ] bread"), "eggs oat milk bread");
        assert_eq!(snippet_of("Only a title"), "");
    }

    #[test]
    fn file_names_are_safe() {
        assert_eq!(file_stem_for("Q4: plan / draft?"), "Q4 plan draft");
        assert_eq!(file_stem_for("..hidden"), "hidden");
        assert_eq!(file_stem_for("  "), UNTITLED);
        assert_eq!(file_stem_for(&"x".repeat(200)).len(), 60);
    }

    #[test]
    fn create_list_and_order_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        let notes = Notes::open(dir.path().join("elavo/notes")).unwrap();
        let a = notes.create("Older note\nbody").unwrap();
        let b = notes.create("Newer note\nbody").unwrap();
        touch(&a, 3600);
        touch(&b, 60);
        fs::write(notes.dir().join("readme.txt"), "not a note").unwrap();
        fs::write(notes.dir().join(".hidden.md"), "hidden").unwrap();
        let list = notes.list().unwrap();
        let titles: Vec<_> = list.iter().map(|n| n.title.as_str()).collect();
        assert_eq!(titles, ["Newer note", "Older note"]);
    }

    #[test]
    fn same_titles_get_numbered_files() {
        let dir = tempfile::tempdir().unwrap();
        let notes = Notes::open(dir.path()).unwrap();
        notes.create("").unwrap();
        notes.create("").unwrap();
        notes.create("Ideas").unwrap();
        notes.create("Ideas").unwrap();
        assert_eq!(names(&notes), ["Ideas 2.md", "Ideas.md", "New Note 2.md", "New Note.md"]);
    }

    #[test]
    fn saving_a_new_title_renames_the_file_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let notes = Notes::open(dir.path()).unwrap();
        let path = notes.create("").unwrap();
        let path = notes.save(&path, "Trip to Big Sur\nPack layers").unwrap();
        assert_eq!(path.file_name().unwrap(), "Trip to Big Sur.md");
        // Typing more doesn't rename again.
        let same = notes.save(&path, "Trip to Big Sur\nPack layers and a camera").unwrap();
        assert_eq!(same, path);
        assert_eq!(names(&notes), ["Trip to Big Sur.md"], "no temporary files left");
        assert_eq!(fs::read_to_string(&path).unwrap(), "Trip to Big Sur\nPack layers and a camera");
    }

    #[test]
    fn a_numbered_note_keeps_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let notes = Notes::open(dir.path()).unwrap();
        notes.create("Ideas").unwrap();
        let second = notes.create("Ideas").unwrap();
        assert_eq!(notes.save(&second, "Ideas\nmore").unwrap(), second);
        // Changing the title to one that is taken picks a free name.
        let third = notes.create("Other").unwrap();
        assert_eq!(notes.save(&third, "Ideas").unwrap().file_name().unwrap(), "Ideas 3.md");
    }

    #[test]
    fn rename_keeps_the_heading_mark_and_the_body() {
        let dir = tempfile::tempdir().unwrap();
        let notes = Notes::open(dir.path()).unwrap();
        let path = notes.create("# Book club\n\n- Piranesi\n").unwrap();
        let path = notes.rename(&path, "Book club picks").unwrap();
        assert_eq!(path.file_name().unwrap(), "Book club picks.md");
        assert_eq!(fs::read_to_string(&path).unwrap(), "# Book club picks\n\n- Piranesi\n");
        assert_eq!(retitle("", "Hello"), "Hello\n");
    }

    #[test]
    fn delete_removes_only_notes_in_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let notes = Notes::open(dir.path().join("notes")).unwrap();
        let path = notes.create("Gone soon").unwrap();
        notes.delete(&path).unwrap();
        assert!(notes.list().unwrap().is_empty());
        let outside = dir.path().join("keep.md");
        fs::write(&outside, "x").unwrap();
        assert!(notes.delete(&outside).is_err());
        assert!(outside.exists());
    }

    #[test]
    fn search_matches_every_word_in_title_or_body() {
        let dir = tempfile::tempdir().unwrap();
        let notes = Notes::open(dir.path()).unwrap();
        notes.create("Sunday soup\nLeeks, potatoes, thyme").unwrap();
        notes.create("Grocery list\n- leeks\n- eggs").unwrap();
        notes.create("Book club\nPiranesi").unwrap();
        let titles = |q: &str| {
            let mut t: Vec<String> = notes.search(q).unwrap().into_iter().map(|n| n.title).collect();
            t.sort();
            t
        };
        assert_eq!(titles("LEEKS"), ["Grocery list", "Sunday soup"]);
        assert_eq!(titles("leeks thyme"), ["Sunday soup"]);
        assert_eq!(titles("zeppelin"), Vec::<String>::new());
        assert_eq!(titles("").len(), 3);
    }

    #[test]
    fn the_default_folder_follows_xdg() {
        // Only the override, so the test doesn't depend on the environment.
        let dir = default_dir();
        assert!(dir.ends_with("elavo/notes") || std::env::var_os("ELAVO_NOTES_DIR").is_some());
    }

    #[test]
    fn tags_come_from_hashtags_only() {
        assert_eq!(tags_of("# Heading\nplan #Trip and #trip, (#home-lab) C# a#b #2026\n```\n#code\n```"), ["trip", "home-lab"]);
        assert!(tags_of("#\n# x").is_empty());
    }

    #[test]
    fn folders_hold_notes_and_keep_them_when_renamed() {
        let dir = tempfile::tempdir().unwrap();
        let notes = Notes::open(dir.path().join("notes")).unwrap();
        let top = notes.create("Top note").unwrap();
        assert_eq!(notes.create_folder("", "Home").unwrap(), "Home");
        assert_eq!(notes.create_folder("Home", "Repairs").unwrap(), "Home/Repairs");
        assert!(notes.create_folder("Home/Repairs/Deeper", "Too deep").is_err(), "four levels is too many");
        let inner = notes.create_in("Home/Repairs", "Wall repair\nspackle").unwrap();
        assert_eq!(notes.folders(), ["Home", "Home/Repairs"]);
        let renamed = notes.save(&inner, "Wall fix\nspackle").unwrap();
        assert_eq!(renamed.parent(), inner.parent(), "stays in its folder");
        let all = notes.list().unwrap();
        assert_eq!(all.len(), 2);
        let found = all.iter().find(|n| n.title == "Wall fix").unwrap();
        assert_eq!(found.folder, "Home/Repairs");
        assert_eq!(all.iter().find(|n| n.path == top).unwrap().folder, "");
        let moved = notes.move_note(&renamed, "").unwrap();
        assert_eq!(moved.parent(), top.parent());
        assert_eq!(notes.load(&moved).unwrap().folder, "");
        assert!(notes.move_note(&moved, "../elsewhere").is_err());
        assert!(notes.create_in("..", "x").is_err());
        notes.delete(&moved).unwrap();
    }
}
