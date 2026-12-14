//! File-type detection and the icons drawn for each type: a 7×3 character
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

/// One terminal cell of an icon: a half-block character whose upper and
/// lower halves are two pixels. `fg`/`bg` of None means the tile background.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ArtCell {
    pub ch: char,
    pub fg: Option<Px>,
    pub bg: Option<Px>,
}

/// Icon size: 10×10 pixels = 10 columns × 5 rows of half-block cells.
pub const ART_W: usize = 10;
pub const ART_H: usize = 5;

const FOLDER: [&str; 10] = [
    "..........",
    "OOOO......",
    "O..OOOOOOO",
    "O........O",
    "OGGGGGGGGO",
    "O........O",
    "O........O",
    "O........O",
    "OOOOOOOOOO",
    "..........",
];

const PAGE: [&str; 10] = [
    ".OOOOOO...",
    ".O....OO..",
    ".O....OOO.",
    ".O......O.",
    ".O......O.",
    ".O......O.",
    ".O......O.",
    ".O......O.",
    ".OOOOOOOO.",
    "..........",
];

const BOX: [&str; 10] = [
    "..........",
    "OOOOOOOOOO",
    "OOOOGGOOOO",
    ".O..GG..O.",
    ".O..GG..O.",
    ".O......O.",
    ".O...DD.O.",
    ".O......O.",
    ".OOOOOOOO.",
    "..........",
];

const DRIVE: [&str; 10] = [
    "..........",
    "..........",
    "OOOOOOOOOO",
    "O........O",
    "OOOOOOOOOO",
    "O........O",
    "O.DDD..G.O",
    "O........O",
    "OOOOOOOOOO",
    "..........",
];

/// Glyphs drawn inside a page: 6 columns × 5 rows at page column 2, row 3.
fn page_glyph(kind: Kind) -> [&'static str; 5] {
    match kind {
        Kind::Executable => [".G....", "..G...", ".G.GG.", "......", "......"],
        Kind::Code => [".G..G.", "G....G", ".G..G.", "......", "......"],
        Kind::Image => ["....G.", "......", "..G...", ".GGG.G", "GGGGGG"],
        Kind::Audio => ["..GGGG", "..G..G", "..G..G", ".GG.GG", ".GG.GG"],
        Kind::Video => ["..G...", "..GG..", "..GGG.", "..GG..", "..G..."],
        Kind::Pdf => [".GGG..", "......", ".DDDD.", "......", ".DDDD."],
        Kind::Document => [".GGGG.", "......", ".DDDD.", "......", ".DDD.."],
        Kind::Spreadsheet => [".GGGG.", ".D..D.", ".DDDD.", ".D..D.", ".DDDD."],
        Kind::Presentation => [".GGGG.", ".G..G.", ".GGGG.", "...D..", "..DDD."],
        Kind::Font => ["..GG..", ".G..G.", ".GGGG.", ".G..G.", ".G..G."],
        Kind::Symlink => ["......", ".G....", ".G..G.", ".GGGGG", "....G."],
        Kind::BrokenLink => [".G..G.", "..GG..", "..GG..", ".G..G.", "......"],
        Kind::Unknown => ["..GG..", "....G.", "...G..", "......", "...G.."],
        // text and anything else page-shaped: lines of text
        _ => ["......", ".DDDD.", "......", ".DDDD.", ".DDD.."],
    }
}

fn bitmap(kind: Kind) -> [[Option<Px>; ART_W]; 10] {
    let base: [&str; 10] = match kind {
        Kind::Folder => FOLDER,
        Kind::Archive => BOX,
        Kind::DiskImage => DRIVE,
        _ => PAGE,
    };
    let px = |c: u8| match c {
        b'O' => Some(Px::Outline),
        b'G' => Some(Px::Glyph),
        b'D' => Some(Px::Detail),
        _ => None,
    };
    let mut m = [[None; ART_W]; 10];
    for (y, row) in base.iter().enumerate() {
        for (x, c) in row.bytes().enumerate() {
            m[y][x] = px(c);
        }
    }
    if !matches!(kind, Kind::Folder | Kind::Archive | Kind::DiskImage) {
        for (dy, row) in page_glyph(kind).iter().enumerate() {
            for (dx, c) in row.bytes().enumerate() {
                if let Some(p) = px(c) {
                    m[3 + dy][2 + dx] = Some(p);
                }
            }
        }
    }
    m
}

/// The icon-view picture for a kind of item, as rows of cells.
pub fn art(kind: Kind) -> Vec<Vec<ArtCell>> {
    let m = bitmap(kind);
    (0..ART_H)
        .map(|r| {
            (0..ART_W)
                .map(|x| {
                    let (top, bot) = (m[2 * r][x], m[2 * r + 1][x]);
                    match (top, bot) {
                        (None, None) => ArtCell { ch: ' ', fg: None, bg: None },
                        (Some(a), None) => ArtCell { ch: '▀', fg: Some(a), bg: None },
                        (None, Some(b)) => ArtCell { ch: '▄', fg: Some(b), bg: None },
                        (Some(a), Some(b)) if a == b => ArtCell { ch: '█', fg: Some(a), bg: None },
                        (Some(a), Some(b)) => ArtCell { ch: '▀', fg: Some(a), bg: Some(b) },
                    }
                })
                .collect()
        })
        .collect()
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
            Kind::Folder, Kind::Image, Kind::Video, Kind::Audio, Kind::Archive, Kind::Pdf, Kind::Document,
            Kind::Spreadsheet, Kind::Presentation, Kind::Code, Kind::Text, Kind::Executable, Kind::DiskImage,
            Kind::Font, Kind::Symlink, Kind::BrokenLink, Kind::Unknown,
        ];
        for (i, a) in kinds.iter().enumerate() {
            for b in &kinds[i + 1..] {
                assert_ne!(bitmap(*a), bitmap(*b), "{a:?} and {b:?} share a picture");
            }
        }
    }
}
