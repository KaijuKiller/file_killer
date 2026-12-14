//! Colour themes, following the Entropy_OS style guide (F1, F2, A3, A4).
//!
//! Everything on screen is coloured by *role* (void, bg, surface, …), never
//! by literal colour. A theme only swaps the values. There are six named
//! themes plus `System`, which reads the Entropy_OS desktop palette and is
//! reloaded when the process receives SIGUSR1.

use ratatui::style::Color;
use std::path::PathBuf;

/// Raw palette values (sRGB), one per role.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub void: [u8; 3],
    pub bg: [u8; 3],
    pub surface: [u8; 3],
    pub raised: [u8; 3],
    pub border: [u8; 3],
    pub fg: [u8; 3],
    pub dim: [u8; 3],
    pub muted: [u8; 3],
    pub accent: [u8; 3],
    pub bright: [u8; 3],
    pub mid: [u8; 3],
    pub bar: [u8; 3],
    pub select: [u8; 3],
    pub ok: [u8; 3],
    pub warn: [u8; 3],
    pub error: [u8; 3],
    pub info: [u8; 3],
}

const fn h(v: u32) -> [u8; 3] {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

const OK: [u8; 3] = h(0x78c878);
const WARN: [u8; 3] = h(0xf0aa3c);
const ERROR: [u8; 3] = h(0xff4e4e);
const INFO: [u8; 3] = h(0x8a9bb3);

/// Entropy: the default (style guide F1).
pub const ENTROPY: Palette = Palette {
    void: h(0x000000),
    bg: h(0x080404),
    surface: h(0x0e0002),
    raised: h(0x241214),
    border: h(0x5a141e),
    fg: h(0xece2e2),
    dim: h(0xc0acac),
    muted: h(0x877070),
    accent: h(0xe11622),
    bright: h(0xff4e4e),
    mid: h(0xa8101b),
    bar: h(0x7d0c12),
    select: h(0x3a0006),
    ok: OK,
    warn: WARN,
    error: ERROR,
    info: INFO,
};

// The other themes: accents, surfaces and bars from the guide's F2 swatches;
// the near-blacks and greys carry the theme's tint the way Entropy's carry red.
const COBALT: Palette = Palette {
    void: h(0x000000),
    bg: h(0x04040a),
    surface: h(0x00040e),
    raised: h(0x121624),
    border: h(0x14285a),
    fg: h(0xe2e6ec),
    dim: h(0xacb4c0),
    muted: h(0x707887),
    accent: h(0x2f6fe0),
    bright: h(0x5aa0ff),
    mid: h(0x1f4fa8),
    bar: h(0x163a7d),
    select: h(0x06163a),
    ok: OK,
    warn: WARN,
    error: ERROR,
    info: INFO,
};
const EMERALD: Palette = Palette {
    void: h(0x000000),
    bg: h(0x040804),
    surface: h(0x000e04),
    raised: h(0x122416),
    border: h(0x145a2c),
    fg: h(0xe2ece4),
    dim: h(0xacc0b0),
    muted: h(0x708774),
    accent: h(0x16b85a),
    bright: h(0x4ee08a),
    mid: h(0x10883f),
    bar: h(0x0c6430),
    select: h(0x00301a),
    ok: OK,
    warn: WARN,
    error: ERROR,
    info: INFO,
};
const AMBER: Palette = Palette {
    void: h(0x000000),
    bg: h(0x080604),
    surface: h(0x0e0800),
    raised: h(0x241c12),
    border: h(0x5a3a14),
    fg: h(0xece8e2),
    dim: h(0xc0b6ac),
    muted: h(0x877d70),
    accent: h(0xe8891a),
    bright: h(0xffb04e),
    mid: h(0xa8600f),
    bar: h(0x7d460b),
    select: h(0x3a1f00),
    ok: OK,
    warn: WARN,
    error: ERROR,
    info: INFO,
};
const AMETHYST: Palette = Palette {
    void: h(0x000000),
    bg: h(0x060408),
    surface: h(0x08000e),
    raised: h(0x1c1224),
    border: h(0x3c145a),
    fg: h(0xe8e2ec),
    dim: h(0xb8acc0),
    muted: h(0x7d7087),
    accent: h(0x9a3ee6),
    bright: h(0xc07cff),
    mid: h(0x6e24a8),
    bar: h(0x521a7d),
    select: h(0x22063a),
    ok: OK,
    warn: WARN,
    error: ERROR,
    info: INFO,
};
const MONO: Palette = Palette {
    void: h(0x000000),
    bg: h(0x060606),
    surface: h(0x0a0a0a),
    raised: h(0x1e1e1e),
    border: h(0x3a3a3a),
    fg: h(0xe8e8e8),
    dim: h(0xb8b8b8),
    muted: h(0x808080),
    accent: h(0xc8c8c8),
    bright: h(0xffffff),
    mid: h(0x909090),
    bar: h(0x686868),
    select: h(0x262626),
    ok: OK,
    warn: WARN,
    error: ERROR,
    info: INFO,
};

/// Theme names in the guide's order, with the blurb shown in the theme menu.
pub const THEMES: [(&str, &str); 7] = [
    ("Entropy", "red & black (default)"),
    ("Cobalt", "blue & black"),
    ("Emerald", "green & black"),
    ("Amber", "orange & black"),
    ("Amethyst", "purple & black"),
    ("Mono", "greys only"),
    ("System", "follows the desktop"),
];

pub const SYSTEM: usize = 6;

/// The options button is always Entropy red, whatever the theme (A1).
pub const OPTIONS_RED: [u8; 3] = ENTROPY.accent;

/// Index into THEMES for a configured name. Old names are aliases (F2).
pub fn index_by_name(name: &str) -> usize {
    let n = name.trim().to_lowercase();
    let n = match n.as_str() {
        "crimson" => "entropy",
        "ocean" => "cobalt",
        "forest" => "emerald",
        "violet" => "amethyst",
        other => other,
    };
    THEMES.iter().position(|(t, _)| t.to_lowercase() == n).unwrap_or(0)
}

pub fn named_palette(idx: usize) -> Palette {
    match idx {
        1 => COBALT,
        2 => EMERALD,
        3 => AMBER,
        4 => AMETHYST,
        5 => MONO,
        SYSTEM => system_palette(),
        _ => ENTROPY,
    }
}

// ---------------------------------------------------------------------------
// System theme: the desktop palette (A4)
// ---------------------------------------------------------------------------

fn entropy_config_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("entropy"))
}

fn palette_files() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(d) = entropy_config_dir() {
        v.push(d.join("palette.toml"));
    }
    v.push(PathBuf::from("/etc/entropy/theme/palette.toml"));
    v
}

/// Running on Entropy_OS (a desktop palette is installed)?
pub fn on_entropy_os() -> bool {
    palette_files().iter().any(|p| p.is_file())
}

fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some(h(v))
}

/// Map palette.toml keys onto the roles. Unknown keys are ignored and missing
/// ones fall back to Entropy.
pub fn palette_from_toml(text: &str) -> Option<Palette> {
    let doc: toml::Table = toml::from_str(text).ok()?;
    let get = |group: &str, key: &str| -> Option<[u8; 3]> {
        doc.get(group)?.as_table()?.get(key)?.as_str().and_then(parse_hex)
    };
    // The accent family is called `red` in Entropy's palette; accept `accent` too.
    let acc = |key: &str| get("red", key).or_else(|| get("accent", key));
    let mut p = ENTROPY;
    let set = |slot: &mut [u8; 3], v: Option<[u8; 3]>| {
        if let Some(v) = v {
            *slot = v;
        }
    };
    set(&mut p.void, get("bg", "void"));
    set(&mut p.bg, get("bg", "base"));
    set(&mut p.surface, get("bg", "surface"));
    set(&mut p.raised, get("bg", "raised"));
    set(&mut p.border, get("bg", "line"));
    set(&mut p.fg, get("fg", "primary"));
    set(&mut p.dim, get("fg", "secondary"));
    set(&mut p.muted, get("fg", "muted"));
    set(&mut p.accent, acc("primary"));
    set(&mut p.bright, acc("bright"));
    set(&mut p.mid, acc("mid"));
    set(&mut p.bar, acc("dim"));
    set(&mut p.select, acc("deep"));
    set(&mut p.ok, get("status", "ok"));
    set(&mut p.warn, get("status", "warn"));
    set(&mut p.error, get("status", "error"));
    set(&mut p.info, get("status", "info"));
    Some(p)
}

/// The user's palette, else the system default, else built-in Entropy.
pub fn system_palette() -> Palette {
    palette_files()
        .iter()
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .find_map(|t| palette_from_toml(&t))
        .unwrap_or(ENTROPY)
}

/// Add file_killer to $XDG_CONFIG_HOME/entropy/themed-apps so Settings
/// signals it (SIGUSR1) when the desktop palette changes. Only on Entropy_OS.
pub fn register_themed_app() {
    let Some(dir) = entropy_config_dir() else { return };
    if !dir.is_dir() {
        return;
    }
    let file = dir.join("themed-apps");
    let current = std::fs::read_to_string(&file).unwrap_or_default();
    if current.lines().any(|l| l.trim() == "file_killer") {
        return;
    }
    let mut text = current;
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str("file_killer\n");
    let _ = std::fs::write(file, text);
}

// ---------------------------------------------------------------------------
// Resolved theme: palette converted to terminal colours
// ---------------------------------------------------------------------------

/// Truecolor terminal? Otherwise colours fall back to the 256-colour palette (A3).
pub fn truecolor() -> bool {
    matches!(std::env::var("COLORTERM").as_deref(), Ok("truecolor") | Ok("24bit"))
}

/// Nearest xterm-256 colour (6×6×6 cube or grey ramp).
fn to_indexed(c: [u8; 3]) -> u8 {
    const LEVELS: [i32; 6] = [0, 95, 135, 175, 215, 255];
    let near = |v: u8| -> usize {
        (0..6).min_by_key(|&i| (LEVELS[i] - v as i32).abs()).unwrap_or(0)
    };
    let (r, g, b) = (near(c[0]), near(c[1]), near(c[2]));
    let cube = [LEVELS[r], LEVELS[g], LEVELS[b]];
    let dist = |a: [i32; 3]| -> i32 {
        (0..3).map(|i| (a[i] - c[i] as i32).pow(2)).sum()
    };
    let avg = (c[0] as i32 + c[1] as i32 + c[2] as i32) / 3;
    let gi = ((avg - 8) / 10).clamp(0, 23);
    let gv = 8 + gi * 10;
    if dist([gv, gv, gv]) < dist(cube) {
        232 + gi as u8
    } else {
        16 + (36 * r + 6 * g + b) as u8
    }
}

/// Every F1 role, resolved to terminal colours. `warn` and `info` are part of
/// the shared palette even where this app has no use for them yet.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub name: &'static str,
    pub void: Color,
    pub bg: Color,
    pub surface: Color,
    pub raised: Color,
    pub border: Color,
    pub fg: Color,
    pub dim: Color,
    pub muted: Color,
    pub accent: Color,
    pub bright: Color,
    pub mid: Color,
    pub bar: Color,
    pub select: Color,
    pub ok: Color,
    pub warn: Color,
    pub error: Color,
    pub info: Color,
    /// Text drawn on an accent fill (white, or black on a light accent).
    pub on_accent: Color,
    /// The always-red options button, and its text.
    pub options: Color,
    pub on_options: Color,
    pub truecolor: bool,
}

impl Theme {
    pub fn new(idx: usize, p: &Palette, truecolor: bool) -> Self {
        let c = |v: [u8; 3]| {
            if truecolor {
                Color::Rgb(v[0], v[1], v[2])
            } else {
                Color::Indexed(to_indexed(v))
            }
        };
        let lum = |v: [u8; 3]| 0.2126 * v[0] as f32 + 0.7152 * v[1] as f32 + 0.0722 * v[2] as f32;
        Theme {
            name: THEMES[idx.min(SYSTEM)].0,
            void: c(p.void),
            bg: c(p.bg),
            surface: c(p.surface),
            raised: c(p.raised),
            border: c(p.border),
            fg: c(p.fg),
            dim: c(p.dim),
            muted: c(p.muted),
            accent: c(p.accent),
            bright: c(p.bright),
            mid: c(p.mid),
            bar: c(p.bar),
            select: c(p.select),
            ok: c(p.ok),
            warn: c(p.warn),
            error: c(p.error),
            info: c(p.info),
            on_accent: if lum(p.accent) > 150.0 { c(p.void) } else { c([255, 255, 255]) },
            options: c(OPTIONS_RED),
            on_options: c([255, 255, 255]),
            truecolor,
        }
    }

    pub fn load(idx: usize) -> Self {
        Theme::new(idx, &named_palette(idx), truecolor())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aliases() {
        assert_eq!(THEMES[index_by_name("Crimson")].0, "Entropy");
        assert_eq!(THEMES[index_by_name("ocean")].0, "Cobalt");
        assert_eq!(THEMES[index_by_name("Forest")].0, "Emerald");
        assert_eq!(THEMES[index_by_name("violet")].0, "Amethyst");
        assert_eq!(THEMES[index_by_name("system")].0, "System");
        assert_eq!(THEMES[index_by_name("nonsense")].0, "Entropy");
    }

    #[test]
    fn palette_file() {
        let p = palette_from_toml("[red]\nprimary = \"#2f6fe0\"\n[bg]\nbase = \"#010203\"\nunknown = \"#ffffff\"\n").unwrap();
        assert_eq!(p.accent, h(0x2f6fe0));
        assert_eq!(p.bg, h(0x010203));
        assert_eq!(p.fg, ENTROPY.fg); // missing key falls back to Entropy
        assert!(palette_from_toml("not toml [").is_none());
    }

    #[test]
    fn indexed_fallback() {
        assert_eq!(to_indexed([0, 0, 0]), 16);
        assert_eq!(to_indexed([255, 255, 255]), 231);
        assert_eq!(to_indexed([0xe1, 0x16, 0x22]), 160); // the guide's Indexed(160)
    }
}
