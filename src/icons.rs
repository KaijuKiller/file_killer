//! File-type detection and the icons drawn for each type: a 7×3 character
//! picture for the icon view, and a single glyph for the details view.

use crate::fs_ops::Entry;
use crate::theme::Theme;
use ratatui::style::Color;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Folder,
    Image,
    Video,
    Audio,
    Archive,
    Pdf,
    Document,
    Spreadsheet,
    Presentation,
    Code,
    Text,
    Executable,
    DiskImage,
    Font,
    Symlink,
    BrokenLink,
    Unknown,
}

const IMAGE: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "bmp", "webp", "ico", "tif", "tiff", "tga", "ppm", "pgm", "pbm", "pnm", "svg", "heic",
    "heif", "avif", "xcf", "psd", "raw", "cr2", "nef", "jxl",
];
const VIDEO: &[&str] = &["mp4", "mkv", "webm", "avi", "mov", "wmv", "flv", "m4v", "mpg", "mpeg", "3gp", "ogv", "vob"];
const AUDIO: &[&str] = &["mp3", "flac", "ogg", "oga", "wav", "m4a", "opus", "aac", "wma", "aiff", "mid", "midi", "ape"];
const ARCHIVE: &[&str] = &[
    "zip", "tar", "gz", "tgz", "xz", "txz", "bz2", "tbz2", "7z", "rar", "zst", "lz", "lzma", "cab", "deb", "rpm", "jar",
    "apk", "cpio", "z",
];
const DOCUMENT: &[&str] = &["doc", "docx", "odt", "rtf", "epub", "tex", "pages", "djvu", "mobi"];
const SPREADSHEET: &[&str] = &["xls", "xlsx", "ods", "csv", "tsv", "numbers"];
const PRESENTATION: &[&str] = &["ppt", "pptx", "odp", "key"];
const CODE: &[&str] = &[
    "rs", "py", "c", "h", "cpp", "hpp", "cc", "cxx", "js", "mjs", "ts", "jsx", "tsx", "go", "java", "kt", "rb", "php", "sh",
    "bash", "zsh", "fish", "lua", "pl", "swift", "cs", "html", "htm", "css", "scss", "json", "toml", "yaml", "yml", "xml",
    "sql", "vim", "cmake", "mk", "dart", "zig", "nim", "hs", "ex", "exs", "erl", "r", "jl", "scala", "vue", "svelte", "ps1",
    "bat", "diff", "patch",
];
const TEXT: &[&str] = &["txt", "md", "markdown", "log", "ini", "cfg", "conf", "rst", "nfo", "org", "desktop", "service"];
const DISK: &[&str] = &["iso", "img", "dmg", "qcow2", "vdi", "vmdk", "vhd", "vhdx"];
const FONT: &[&str] = &["ttf", "otf", "woff", "woff2", "pfb", "bdf", "pcf"];
const CODE_NAMES: &[&str] = &["makefile", "dockerfile", "cmakelists.txt", "pkgbuild", "cargo.lock", "justfile", "rakefile"];
const TEXT_NAMES: &[&str] = &["readme", "license", "copying", "authors", "changelog", "todo", "install"];

pub fn kind_of(e: &Entry) -> Kind {
    if e.broken_link {
        return Kind::BrokenLink;
    }
    if e.is_dir {
        return Kind::Folder;
    }
    if e.is_symlink {
        return Kind::Symlink;
    }
    let lower = e.name.to_lowercase();
    if CODE_NAMES.contains(&lower.as_str()) {
        return Kind::Code;
    }
    if TEXT_NAMES.contains(&lower.as_str()) {
        return Kind::Text;
    }
    let ext = e.extension();
    let is = |list: &[&str]| list.contains(&ext.as_str());
    if is(IMAGE) {
        Kind::Image
    } else if is(VIDEO) {
        Kind::Video
    } else if is(AUDIO) {
        Kind::Audio
    } else if is(ARCHIVE) {
        Kind::Archive
    } else if ext == "pdf" {
        Kind::Pdf
    } else if is(DOCUMENT) {
        Kind::Document
    } else if is(SPREADSHEET) {
        Kind::Spreadsheet
    } else if is(PRESENTATION) {
        Kind::Presentation
    } else if is(CODE) {
        Kind::Code
    } else if is(TEXT) {
        Kind::Text
    } else if is(DISK) {
        Kind::DiskImage
    } else if is(FONT) {
        Kind::Font
    } else if e.is_exec() {
        Kind::Executable
    } else {
        Kind::Unknown
    }
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Folder => "Folder",
            Kind::Image => "Image",
            Kind::Video => "Video",
            Kind::Audio => "Audio",
            Kind::Archive => "Archive",
            Kind::Pdf => "PDF document",
            Kind::Document => "Document",
            Kind::Spreadsheet => "Spreadsheet",
            Kind::Presentation => "Presentation",
            Kind::Code => "Source code",
            Kind::Text => "Text",
            Kind::Executable => "Program",
            Kind::DiskImage => "Disk image",
            Kind::Font => "Font",
            Kind::Symlink => "Link",
            Kind::BrokenLink => "Broken link",
            Kind::Unknown => "File",
        }
    }

    pub fn color(self, t: &Theme) -> Color {
        if t.name == "Mono" {
            return match self {
                Kind::Folder => t.dir,
                Kind::BrokenLink => t.dim,
                _ => t.fg,
            };
        }
        match self {
            Kind::Folder => t.dir,
            Kind::Image => Color::Rgb(200, 120, 255),
            Kind::Video => Color::Rgb(255, 110, 180),
            Kind::Audio => Color::Rgb(80, 210, 230),
            Kind::Archive => Color::Rgb(220, 160, 80),
            Kind::Pdf => Color::Rgb(245, 75, 75),
            Kind::Document => Color::Rgb(90, 150, 255),
            Kind::Spreadsheet => Color::Rgb(90, 205, 110),
            Kind::Presentation => Color::Rgb(250, 150, 60),
            Kind::Code => Color::Rgb(150, 225, 120),
            Kind::Text => Color::Rgb(210, 210, 210),
            Kind::Executable => t.exec,
            Kind::DiskImage => Color::Rgb(175, 180, 205),
            Kind::Font => Color::Rgb(230, 200, 120),
            Kind::Symlink => t.link,
            Kind::BrokenLink => t.error,
            Kind::Unknown => Color::Rgb(150, 150, 150),
        }
    }

    /// One-cell glyph for the details (text) view.
    pub fn glyph(self) -> &'static str {
        match self {
            Kind::Folder => "▰",
            Kind::Image => "▨",
            Kind::Video => "▶",
            Kind::Audio => "♪",
            Kind::Archive => "▤",
            Kind::Pdf | Kind::Document | Kind::Presentation => "▤",
            Kind::Spreadsheet => "▦",
            Kind::Code => "‹",
            Kind::Text => "≡",
            Kind::Executable => "✱",
            Kind::DiskImage => "◎",
            Kind::Font => "ƒ",
            Kind::Symlink => "↪",
            Kind::BrokenLink => "↯",
            Kind::Unknown => "·",
        }
    }
}

fn page(badge: &str) -> [String; 3] {
    let b: String = badge.chars().take(5).collect();
    [
        "▛▀▀▀▀▀▜".into(),
        format!("▌{b:^5}▐"),
        "▙▄▄▄▄▄▟".into(),
    ]
}

/// The 7×3 picture shown in the icon view.
pub fn art(kind: Kind, e: &Entry) -> [String; 3] {
    let s = |a: &str, b: &str, c: &str| [a.to_string(), b.to_string(), c.to_string()];
    let ext = e.extension().to_uppercase();
    let badge = |fallback: &str| if ext.is_empty() || ext.chars().count() > 5 { fallback.to_string() } else { ext.clone() };
    match kind {
        Kind::Folder => s("▄▄▄▄   ", "███████", "███████"),
        Kind::Image => s("▛▀▀▀▀▀▜", "▌  ▗▖ ▐", "▙▟██▙▄▟"),
        Kind::Video => s("▞▞▞▞▞▞▞", "█  ▶  █", "█▄▄▄▄▄█"),
        Kind::Audio => s("  ▐▀▀▀█", "  ▐   █", "▟█▌ ▟█▌"),
        Kind::Archive => s("▛▀▀█▀▀▜", "▌  ▓  ▐", "▙▄▄█▄▄▟"),
        Kind::Executable => s("▛▀▀▀▀▀▜", "▌ >_  ▐", "▙▄▄▄▄▄▟"),
        Kind::DiskImage => s("▗▟▀▀▀▙▖", "▐▌ o ▐▌", "▝▜▄▄▄▛▘"),
        Kind::Pdf => page("PDF"),
        Kind::Font => page("Aa"),
        Kind::Symlink => page(&format!("↪{}", badge("LINK").chars().take(4).collect::<String>())),
        Kind::BrokenLink => page("✗LNK"),
        Kind::Text => page(&badge("TXT")),
        Kind::Code => page(&badge("</>")),
        _ => page(&badge("FILE")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Width of every icon picture, in cells.
    const ART_W: usize = 7;

    fn entry(name: &str, dir: bool) -> Entry {
        Entry {
            name: name.into(),
            path: PathBuf::from(name),
            is_dir: dir,
            is_symlink: false,
            broken_link: false,
            size: 0,
            modified: None,
            mode: 0o644,
        }
    }

    #[test]
    fn kinds() {
        assert_eq!(kind_of(&entry("a.PNG", false)), Kind::Image);
        assert_eq!(kind_of(&entry("song.flac", false)), Kind::Audio);
        assert_eq!(kind_of(&entry("x.tar.gz", false)), Kind::Archive);
        assert_eq!(kind_of(&entry("Makefile", false)), Kind::Code);
        assert_eq!(kind_of(&entry("docs", true)), Kind::Folder);
        assert_eq!(kind_of(&entry("mystery", false)), Kind::Unknown);
    }

    #[test]
    fn art_is_fixed_width() {
        for name in ["a.png", "b.mp4", "c.mp3", "d.zip", "e.pdf", "f.rs", "g", "h.iso", "i.verylongext", "dir"] {
            let e = entry(name, name == "dir");
            for line in art(kind_of(&e), &e) {
                assert_eq!(line.chars().count(), ART_W, "{name}: {line:?}");
            }
        }
    }
}
