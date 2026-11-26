//! App preferences for Elavo Notes, stored in `~/.config/elavo/notes.toml`
//! (`ELAVO_NOTES_SETTINGS_FILE` overrides). No secrets live here.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EditorMode {
    #[default]
    Rich,
    Markdown,
}

impl EditorMode {
    pub fn as_str(self) -> &'static str {
        match self {
            EditorMode::Rich => "rich",
            EditorMode::Markdown => "markdown",
        }
    }

    pub fn parse(value: &str) -> Option<EditorMode> {
        match value.trim().trim_matches('"').to_ascii_lowercase().as_str() {
            "rich" => Some(EditorMode::Rich),
            "markdown" => Some(EditorMode::Markdown),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotesSettings {
    pub mode: EditorMode,
}

impl NotesSettings {
    /// `$ELAVO_NOTES_SETTINGS_FILE`, else `$XDG_CONFIG_HOME/elavo/notes.toml`,
    /// else `~/.config/elavo/notes.toml`.
    pub fn default_path() -> PathBuf {
        if let Some(file) = std::env::var_os("ELAVO_NOTES_SETTINGS_FILE").filter(|p| !p.is_empty()) {
            return PathBuf::from(file);
        }
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"));
        config.join("elavo").join("notes.toml")
    }

    pub fn load(path: &Path) -> io::Result<NotesSettings> {
        let mut settings = NotesSettings::default();
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(settings),
            Err(error) => return Err(error),
        };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                if key.trim() == "mode" {
                    if let Some(mode) = EditorMode::parse(value) {
                        settings.mode = mode;
                    }
                }
            }
        }
        Ok(settings)
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        let content = format!("mode = \"{}\"\n", self.mode.as_str());
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("notes.toml");
        let temp = path.with_file_name(format!(".{name}.saving"));
        fs::write(&temp, content)?;
        fs::rename(&temp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_settings_default_to_rich_and_save_roundtrips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("elavo/notes.toml");
        let loaded = NotesSettings::load(&path).unwrap();
        assert_eq!(loaded.mode, EditorMode::Rich);

        let updated = NotesSettings { mode: EditorMode::Markdown };
        updated.save(&path).unwrap();
        assert_eq!(NotesSettings::load(&path).unwrap().mode, EditorMode::Markdown);

        let rich = NotesSettings { mode: EditorMode::Rich };
        rich.save(&path).unwrap();
        assert_eq!(NotesSettings::load(&path).unwrap().mode, EditorMode::Rich);
    }
}
