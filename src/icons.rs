//! File-type detection and the icons drawn for each type: a 10×5-character
//! picture for the icon view, and a single glyph for the details view.

use crate::fs_ops::Entry;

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
    /// HTML, XML and other markup.
    Markup,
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
    "zip", "tar", "gz", "tgz", "xz", "txz", "bz2", "tbz2", "7z", "rar", "zst", "lz", "lzma", "cab", "deb", "rpm",
    "jar", "apk", "cpio", "z",
];
const DOCUMENT: &[&str] = &["doc", "docx", "odt", "rtf", "epub", "tex", "pages", "djvu", "mobi"];
const SPREADSHEET: &[&str] = &["xls", "xlsx", "ods", "csv", "tsv", "numbers"];
const PRESENTATION: &[&str] = &["ppt", "pptx", "odp", "key"];
const MARKUP: &[&str] = &["html", "htm", "xhtml", "xml", "xsl", "xslt", "plist", "rss", "atom"];
const CODE: &[&str] = &[
    "rs", "py", "c", "h", "cpp", "hpp", "cc", "cxx", "js", "mjs", "ts", "jsx", "tsx", "go", "java", "kt", "rb", "php",
    "lua", "pl", "swift", "cs", "css", "scss", "json", "toml", "yaml", "yml", "sql", "vim", "cmake", "mk", "dart",
    "zig", "nim", "hs", "ex", "exs", "erl", "r", "jl", "scala", "vue", "svelte", "diff", "patch",
];
/// Shell scripts share the program icon (OS10: "executable and scripts (>_)").
const SCRIPT: &[&str] = &["sh", "bash", "zsh", "fish", "ksh", "csh", "ps1", "bat", "cmd", "command"];
const TEXT: &[&str] =
    &["txt", "md", "markdown", "log", "ini", "cfg", "conf", "rst", "nfo", "org", "desktop", "service"];
const DISK: &[&str] = &["iso", "img", "dmg", "qcow2", "vdi", "vmdk", "vhd", "vhdx"];
const FONT: &[&str] = &["ttf", "otf", "woff", "woff2", "pfb", "bdf", "pcf"];
const CODE_NAMES: &[&str] =
    &["makefile", "dockerfile", "cmakelists.txt", "pkgbuild", "cargo.lock", "justfile", "rakefile"];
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
    } else if is(MARKUP) {
        Kind::Markup
    } else if is(SCRIPT) {
        Kind::Executable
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
            Kind::Markup => "Markup (HTML / XML)",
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

    /// One-cell glyph for the details (text) view.
    pub fn glyph(self) -> &'static str {
        match self {
            Kind::Folder => "▰",
            Kind::Image => "▨",
            Kind::Video => "▶",
            Kind::Audio => "♪",
            Kind::Archive => "▤",
            Kind::Pdf | Kind::Document | Kind::Presentation | Kind::Text => "≡",
            Kind::Spreadsheet => "▦",
            Kind::Markup => "<",
            Kind::Code => "‹",
            Kind::Executable => "›",
            Kind::DiskImage => "◎",
            Kind::Font => "ƒ",
            Kind::Symlink => "↪",
            Kind::BrokenLink => "↯",
            Kind::Unknown => "?",
        }
    }
}

// ---------------------------------------------------------------------------
// Icon-view pictures, drawn to the style guide's icon rules (OS10):
// an outline in `accent` whose shape names the kind of thing (folder, page
// with a folded corner, taped box, drive), one glyph inside in `bright`, and
// at most a small detail in `fg`. No text, no other colours.
// ---------------------------------------------------------------------------

/// Which role a pixel is drawn in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Px {
    Outline,
    Glyph,
    Detail,
}

/// One terminal cell of an icon: a character drawn in a role colour on the
/// tile background (`bg` None), or on a second role colour.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ArtCell {
    pub ch: char,
    pub fg: Option<Px>,
    pub bg: Option<Px>,
}

/// Icon size in terminal cells.
#[cfg_attr(not(test), allow(dead_code))]
pub const ART_W: usize = 10;
pub const ART_H: usize = 5;

// Outlines are heavy box-drawing lines (about a quarter of a cell thick).
// Each picture is ART_H rows of ART_W characters plus a matching row of
// roles: O outline (accent), G glyph (bright), D detail (fg), space = none.

const FOLDER: ([&str; 5], [&str; 5]) = (
    ["┏━━━┓     ", "┃   ┗━━━━┓", "┣━━━━━━━━┫", "┃        ┃", "┗━━━━━━━━┛"],
    ["OOOOO     ", "OOOOOOOOOO", "OGGGGGGGGO", "O        O", "OOOOOOOOOO"],
);

/// A page with a folded corner; glyphs go inside (rows 1-3, columns 2-7,
/// row 1 only up to column 5 because of the fold).
const PAGE: ([&str; 5], [&str; 5]) = (
    [" ┏━━━━┓   ", " ┃    ┗━┓ ", " ┃      ┃ ", " ┃      ┃ ", " ┗━━━━━━┛ "],
    [" OOOOOO   ", " OOOOOOOO ", " O      O ", " O      O ", " OOOOOOOO "],
);

/// A taped box: lid wider than the body, tape in bright, a label in fg.
const BOX: ([&str; 5], [&str; 5]) = (
    ["┏━━━━━━━━┓", "┗┳━━━━━━┳┛", " ┃  ▐▌  ┃ ", " ┃  ──  ┃ ", " ┗━━━━━━┛ "],
    ["OOOOOOOOOO", "OOOOOOOOOO", " O  GG  O ", " O  DD  O ", " OOOOOOOO "],
);

/// A drive: a slot, a label line and a light.
const DRIVE: ([&str; 5], [&str; 5]) = (
    ["          ", "┏━━━━━━━━┓", "┣━━━━━━━━┫", "┃ ───  ● ┃", "┗━━━━━━━━┛"],
    ["          ", "OOOOOOOOOO", "OOOOOOOOOO", "O DDD  G O", "OOOOOOOOOO"],
);

/// Glyphs drawn on a page: (row, column, text, role). Spaces in `text` are skipped.
fn page_glyph(kind: Kind) -> &'static [(usize, usize, &'static str, char)] {
    match kind {
        Kind::Executable => &[(1, 3, "▄", 'G'), (2, 3, "▄▀", 'G'), (3, 5, "▀▀", 'G')],
        Kind::Markup => &[
            (2, 2, "▄▀", 'G'),
            (2, 6, "▀▄", 'G'),
            (3, 3, "▀", 'G'),
            (3, 6, "▀", 'G'),
            (2, 5, "╱", 'D'),
            (3, 4, "╱", 'D'),
        ],
        Kind::Code => &[(2, 2, "▄▀", 'G'), (2, 6, "▀▄", 'G'), (3, 3, "▀", 'G'), (3, 6, "▀", 'G')],
        Kind::Image => &[(2, 6, "●", 'G'), (3, 2, "▂▅▇▅▃▂", 'G')],
        Kind::Audio => &[(1, 4, "▄▄", 'G'), (2, 4, "█▀", 'G'), (3, 3, "██", 'G')],
        Kind::Video => &[(1, 4, "▄", 'G'), (2, 4, "██", 'G'), (3, 4, "▀", 'G')],
        Kind::Unknown => &[(1, 3, "▄▄▄", 'G'), (2, 4, "▄▀", 'G'), (3, 4, "▄", 'G')],
        Kind::Pdf => &[(1, 2, "▄▄", 'G'), (2, 2, "██", 'G'), (2, 5, "──", 'D'), (3, 2, "─────", 'D')],
        Kind::Document => &[(1, 2, "▀▀▀", 'G'), (2, 2, "─────", 'D'), (3, 2, "────", 'D')],
        Kind::Spreadsheet => &[(1, 2, "▄▄▄▄", 'G'), (2, 2, "┼─┼─┼", 'D'), (3, 2, "┼─┼─┼", 'D')],
        Kind::Presentation => &[(1, 2, "▄▄▄▄", 'G'), (2, 2, "▀▀▀▀", 'G'), (3, 3, "╱╲", 'D')],
        Kind::Font => &[(1, 3, "▄▀▄", 'G'), (2, 3, "█▀█", 'G'), (3, 3, "▀ ▀", 'G')],
        Kind::Symlink => &[(2, 2, "█  ▄", 'G'), (3, 2, "▀▀▀█▀", 'G')],
        Kind::BrokenLink => &[(2, 3, "▀▄▀", 'G'), (3, 3, "▄▀▄", 'G')],
        // text and anything else page-shaped: lines of text
        _ => &[(1, 2, "───", 'D'), (2, 2, "─────", 'D'), (3, 2, "────", 'D')],
    }
}

fn role(c: char) -> Option<Px> {
    match c {
        'O' => Some(Px::Outline),
        'G' => Some(Px::Glyph),
        'D' => Some(Px::Detail),
        _ => None,
    }
}

/// The icon-view picture for a kind of item, as rows of cells.
pub fn art(kind: Kind) -> Vec<Vec<ArtCell>> {
    let (chars, roles) = match kind {
        Kind::Folder => FOLDER,
        Kind::Archive => BOX,
        Kind::DiskImage => DRIVE,
        _ => PAGE,
    };
    let mut grid: Vec<Vec<ArtCell>> = chars
        .iter()
        .zip(roles.iter())
        .map(|(c, r)| c.chars().zip(r.chars()).map(|(ch, rc)| ArtCell { ch, fg: role(rc), bg: None }).collect())
        .collect();
    if !matches!(kind, Kind::Folder | Kind::Archive | Kind::DiskImage) {
        for &(row, col, text, rc) in page_glyph(kind) {
            for (i, ch) in text.chars().enumerate() {
                if ch != ' ' {
                    grid[row][col + i] = ArtCell { ch, fg: role(rc), bg: None };
                }
            }
        }
    }
    grid
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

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
    fn art_is_fixed_size() {
        for name in ["a.png", "b.mp4", "c.mp3", "d.zip", "e.pdf", "f.rs", "g", "h.iso", "i.verylongext", "dir"] {
            let e = entry(name, name == "dir");
            let a = art(kind_of(&e));
            assert_eq!(a.len(), ART_H, "{name}");
            assert!(a.iter().all(|row| row.len() == ART_W), "{name}");
        }
    }

    #[test]
    fn kinds_look_different() {
        let kinds = [
            Kind::Folder,
            Kind::Image,
            Kind::Video,
            Kind::Audio,
            Kind::Archive,
            Kind::Pdf,
            Kind::Document,
            Kind::Spreadsheet,
            Kind::Presentation,
            Kind::Markup,
            Kind::Code,
            Kind::Text,
            Kind::Executable,
            Kind::DiskImage,
            Kind::Font,
            Kind::Symlink,
            Kind::BrokenLink,
            Kind::Unknown,
        ];
        for (i, a) in kinds.iter().enumerate() {
            for b in &kinds[i + 1..] {
                assert_ne!(art(*a), art(*b), "{a:?} and {b:?} share a picture");
            }
        }
    }

    #[test]
    fn glyphs_stay_inside_the_page() {
        // Every glyph cell lands on a blank interior cell of the page outline.
        let (chars, _) = PAGE;
        let page: Vec<Vec<char>> = chars.iter().map(|r| r.chars().collect()).collect();
        for kind in [
            Kind::Executable,
            Kind::Markup,
            Kind::Code,
            Kind::Image,
            Kind::Audio,
            Kind::Video,
            Kind::Unknown,
            Kind::Pdf,
            Kind::Document,
            Kind::Spreadsheet,
            Kind::Presentation,
            Kind::Font,
            Kind::Symlink,
            Kind::BrokenLink,
            Kind::Text,
        ] {
            for &(row, col, text, _) in page_glyph(kind) {
                for (i, ch) in text.chars().enumerate() {
                    if ch != ' ' {
                        assert_eq!(page[row][col + i], ' ', "{kind:?} draws over the outline at {row},{}", col + i);
                    }
                }
            }
        }
    }

    #[test]
    fn scripts_and_markup() {
        assert_eq!(kind_of(&entry("build.sh", false)), Kind::Executable);
        assert_eq!(kind_of(&entry("index.html", false)), Kind::Markup);
        assert_eq!(kind_of(&entry("main.rs", false)), Kind::Code);
    }
}
