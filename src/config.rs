//! Persistent settings, stored in `~/.config/file_killer/config.toml`.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum SortKey {
    Name,
    Size,
    Modified,
    Type,
}

impl SortKey {
    pub fn next(self) -> Self {
        match self {
            SortKey::Name => SortKey::Size,
            SortKey::Size => SortKey::Modified,
            SortKey::Modified => SortKey::Type,
            SortKey::Type => SortKey::Name,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            SortKey::Name => "Name",
            SortKey::Size => "Size",
            SortKey::Modified => "Modified",
            SortKey::Type => "Type",
        }
    }
}

/// Layout of the main file panel.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum ViewMode {
    /// Grid of large icons, like Dolphin's icon view.
    Icons,
    /// One row per item with size and date columns.
    Details,
}

impl ViewMode {
    pub fn toggle(self) -> Self {
        match self {
            ViewMode::Icons => ViewMode::Details,
            ViewMode::Details => ViewMode::Icons,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            ViewMode::Icons => "Icons",
            ViewMode::Details => "Details (text)",
        }
    }
}

/// How image thumbnails are drawn in the preview panel.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum ThumbMode {
    /// imgcat when the terminal supports it, ASCII otherwise.
    Auto,
    /// Always use the imgcat (iTerm2 inline image) protocol.
    Imgcat,
    /// Always use coloured ASCII art.
    Ascii,
    /// No thumbnails.
    Off,
}

impl ThumbMode {
    pub fn next(self) -> Self {
        match self {
            ThumbMode::Auto => ThumbMode::Imgcat,
            ThumbMode::Imgcat => ThumbMode::Ascii,
            ThumbMode::Ascii => ThumbMode::Off,
            ThumbMode::Off => ThumbMode::Auto,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            ThumbMode::Auto => "Auto (imgcat, ASCII fallback)",
            ThumbMode::Imgcat => "imgcat",
            ThumbMode::Ascii => "ASCII",
            ThumbMode::Off => "Off",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    pub theme: String,
    pub view_mode: ViewMode,
    pub smb_enabled: bool,
    pub show_hidden: bool,
    pub show_preview: bool,
    pub thumb_mode: ThumbMode,
    pub sort_key: SortKey,
    pub sort_reverse: bool,
    pub dirs_first: bool,
    pub confirm_trash: bool,
    pub bookmarks: Vec<PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            // Entropy_OS apps follow the desktop; elsewhere Entropy is the default (F2).
            theme: if crate::theme::on_entropy_os() { "System" } else { "Entropy" }.into(),
            view_mode: ViewMode::Icons,
            smb_enabled: false,
            show_hidden: false,
            show_preview: true,
            thumb_mode: ThumbMode::Auto,
            sort_key: SortKey::Name,
            sort_reverse: false,
            dirs_first: true,
            confirm_trash: false,
            bookmarks: Vec::new(),
        }
    }
}

impl Config {
    /// Portable mode: when a `config.toml` sits next to the executable,
    /// settings are read from and saved to that file instead of ~/.config.
    pub fn portable_path() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
        let p = exe.parent()?.join("config.toml");
        p.is_file().then_some(p)
    }

    pub fn path() -> Option<PathBuf> {
        Self::portable_path().or_else(|| dirs::config_dir().map(|d| d.join("file_killer").join("config.toml")))
    }

    pub fn load() -> Self {
        Self::path()
            .and_then(|p| fs::read_to_string(p).ok())
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::path().ok_or("no config directory")?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let s = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        fs::write(path, s).map_err(|e| e.to_string())
    }
}
