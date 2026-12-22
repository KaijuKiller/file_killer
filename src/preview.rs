//! Thumbnails for the preview panel.
//!
//! Images are shown with the imgcat protocol (the iTerm2 inline-image escape
//! sequence that the `imgcat` tool emits) when the terminal supports it, and
//! as coloured ASCII art otherwise. Decoding happens on a worker thread.

use base64::Engine;
use image::imageops::FilterType;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ImgMode {
    Imgcat,
    Ascii,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct ThumbKey {
    pub path: PathBuf,
    pub cols: u16,
    pub rows: u16,
    pub mode: ImgMode,
}

/// One row of an ASCII thumbnail: (character, rgb colour) per cell.
pub type AsciiRow = Vec<(char, (u8, u8, u8))>;

pub enum ThumbData {
    /// Escape sequence ready to write, and the cell size it occupies.
    Imgcat { payload: String, cols: u16, rows: u16 },
    /// Rows of (character, rgb colour).
    Ascii(Vec<AsciiRow>),
    Error(String),
}

pub struct ThumbResult {
    pub key: ThumbKey,
    pub data: ThumbData,
    pub dims: (u32, u32),
}

const IMAGE_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "bmp", "webp", "ico", "tif", "tiff", "tga", "ppm", "pgm", "pbm", "pnm",
];

pub fn is_image(p: &Path) -> bool {
    p.extension()
        .map(|e| IMAGE_EXTS.contains(&e.to_string_lossy().to_lowercase().as_str()))
        .unwrap_or(false)
}

/// Does this terminal understand the imgcat (iTerm2 inline image) protocol?
/// Override with FILE_KILLER_IMGCAT=1 / 0.
pub fn detect_imgcat() -> bool {
    if let Ok(v) = std::env::var("FILE_KILLER_IMGCAT") {
        return v == "1" || v.eq_ignore_ascii_case("true");
    }
    let tp = std::env::var("TERM_PROGRAM").unwrap_or_default();
    let lc = std::env::var("LC_TERMINAL").unwrap_or_default();
    let term = std::env::var("TERM").unwrap_or_default();
    matches!(
        tp.as_str(),
        "iTerm.app" | "WezTerm" | "mintty" | "Tabby" | "rio" | "Hyper" | "WarpTerminal" | "vscode"
    ) || lc == "iTerm2"
        || term.contains("wezterm")
        || term.contains("mintty")
        || std::env::var_os("WEZTERM_EXECUTABLE").is_some()
        || std::env::var_os("KONSOLE_VERSION").is_some()
}

pub struct PreviewWorker {
    tx: Sender<ThumbKey>,
    pub rx: Receiver<ThumbResult>,
}

impl PreviewWorker {
    pub fn new() -> Self {
        let (req_tx, req_rx) = mpsc::channel::<ThumbKey>();
        let (res_tx, res_rx) = mpsc::channel();
        thread::spawn(move || {
            while let Ok(mut key) = req_rx.recv() {
                // Only render the most recent request.
                while let Ok(k) = req_rx.try_recv() {
                    key = k;
                }
                let (data, dims) = render(&key);
                if res_tx.send(ThumbResult { key, data, dims }).is_err() {
                    break;
                }
            }
        });
        PreviewWorker { tx: req_tx, rx: res_rx }
    }

    pub fn request(&self, key: ThumbKey) {
        let _ = self.tx.send(key);
    }
}

/// Fit an image of `w`×`h` pixels into `cols`×`rows` cells (a cell is ~1:2).
fn fit_cells(w: u32, h: u32, cols: u16, rows: u16) -> (u16, u16) {
    let aspect = w as f64 / h.max(1) as f64;
    let mut cw = cols as f64;
    let mut ch = cw / aspect / 2.0;
    if ch > rows as f64 {
        ch = rows as f64;
        cw = ch * aspect * 2.0;
    }
    ((cw.round() as u16).clamp(1, cols.max(1)), (ch.round() as u16).clamp(1, rows.max(1)))
}

fn render(key: &ThumbKey) -> (ThumbData, (u32, u32)) {
    let img = match image::ImageReader::open(&key.path)
        .and_then(|r| r.with_guessed_format())
        .map_err(|e| e.to_string())
        .and_then(|r| r.decode().map_err(|e| e.to_string()))
    {
        Ok(i) => i,
        Err(e) => return (ThumbData::Error(e), (0, 0)),
    };
    let dims = (img.width(), img.height());
    let (cw, ch) = fit_cells(dims.0, dims.1, key.cols, key.rows);
    match key.mode {
        ImgMode::Imgcat => {
            let thumb = img.thumbnail(cw as u32 * 10, ch as u32 * 20);
            let mut png = Vec::new();
            if let Err(e) = thumb.write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png) {
                return (ThumbData::Error(e.to_string()), dims);
            }
            let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
            let name = base64::engine::general_purpose::STANDARD
                .encode(key.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
            let seq = format!(
                "\x1b]1337;File=name={name};inline=1;size={};width={cw};height={ch};preserveAspectRatio=1:{b64}\x07",
                png.len()
            );
            let payload = if std::env::var_os("TMUX").is_some() {
                // tmux passthrough: wrap and double the escape characters.
                format!("\x1bPtmux;{}\x1b\\", seq.replace('\x1b', "\x1b\x1b"))
            } else {
                seq
            };
            (ThumbData::Imgcat { payload, cols: cw, rows: ch }, dims)
        }
        ImgMode::Ascii => {
            const RAMP: &[u8] = b" .:-=+*#%@";
            let small = img.resize_exact(cw as u32, ch as u32, FilterType::Triangle).to_rgba8();
            let mut rows = Vec::with_capacity(ch as usize);
            for y in 0..small.height() {
                let mut row = Vec::with_capacity(cw as usize);
                for x in 0..small.width() {
                    let p = small.get_pixel(x, y).0;
                    let a = p[3] as f32 / 255.0;
                    let (r, g, b) = (
                        (p[0] as f32 * a) as u8,
                        (p[1] as f32 * a) as u8,
                        (p[2] as f32 * a) as u8,
                    );
                    let lum = 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32;
                    let idx = ((lum / 255.0) * (RAMP.len() - 1) as f32).round() as usize;
                    let c = RAMP[idx.min(RAMP.len() - 1)] as char;
                    // Lift very dark colours a little so the glyph stays visible.
                    let boost = |v: u8| v.max(40);
                    row.push((c, (boost(r), boost(g), boost(b))));
                }
                rows.push(row);
            }
            (ThumbData::Ascii(rows), dims)
        }
    }
}

/// Text preview: first lines of a file, or None when it looks binary.
pub fn text_preview(p: &Path, max_lines: usize) -> Option<Vec<String>> {
    use std::io::Read;
    let mut f = std::fs::File::open(p).ok()?;
    let mut buf = vec![0u8; 16 * 1024];
    let n = f.read(&mut buf).ok()?;
    buf.truncate(n);
    if buf.contains(&0) {
        return None;
    }
    let s = String::from_utf8_lossy(&buf);
    Some(
        s.lines()
            .take(max_lines)
            .map(|l| l.replace('\t', "    ").chars().filter(|c| !c.is_control()).collect())
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fit() {
        // square image in a wide box: height limited, width = 2*height
        assert_eq!(fit_cells(100, 100, 40, 10), (20, 10));
        // wide image
        assert_eq!(fit_cells(400, 100, 40, 20), (40, 5));
    }
}
