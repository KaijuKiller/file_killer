//! Application state and input handling.

use crate::config::{Config, SortKey, ThumbMode, ViewMode};
use crate::drives;
use crate::fs_ops::{self, Entry, JobMsg};
use crate::network::{self, Creds, MountedShare, NetMsg, SmbHost};
use crate::preview::{self, ImgMode, PreviewWorker, ThumbKey, ThumbResult};
use crate::theme::{self, Theme, THEMES};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;
use ratatui::widgets::{ListState, TableState};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Sidebar,
    Main,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MainView {
    Files,
    Network,
}

#[derive(Clone)]
pub enum SideItem {
    Header(&'static str),
    Place {
        label: String,
        icon: &'static str,
        path: PathBuf,
        bookmark: bool,
    },
    Trash,
    Network,
    Mount(usize),
    /// A plugged-in drive (App::drives), and the line under it with its space.
    Drive(usize),
    DriveSpace(usize),
}

impl SideItem {
    /// Rows the cursor stops on (not headings or a drive's space line).
    pub fn selectable(&self) -> bool {
        !matches!(self, SideItem::Header(_) | SideItem::DriveSpace(_))
    }
}

/// Something the main loop must do outside the TUI (run a program in the terminal).
pub enum Action {
    Run { program: String, args: Vec<String>, cwd: PathBuf },
}

#[derive(Clone, Default)]
pub struct Input {
    pub value: String,
    /// Cursor position in characters.
    pub cursor: usize,
}

impl Input {
    pub fn new(s: &str) -> Self {
        Input { value: s.to_string(), cursor: s.chars().count() }
    }
    fn byte_idx(&self, ci: usize) -> usize {
        self.value.char_indices().nth(ci).map(|(b, _)| b).unwrap_or(self.value.len())
    }
    fn len(&self) -> usize {
        self.value.chars().count()
    }
    /// Returns true when the key was consumed.
    pub fn handle(&mut self, k: KeyEvent) -> bool {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        match k.code {
            KeyCode::Char('u') if ctrl => {
                self.value.clear();
                self.cursor = 0;
            }
            KeyCode::Char('a') if ctrl => self.cursor = 0,
            KeyCode::Char('e') if ctrl => self.cursor = self.len(),
            KeyCode::Char('w') if ctrl => {
                let chars: Vec<char> = self.value.chars().collect();
                let mut i = self.cursor;
                while i > 0 && chars[i - 1] == ' ' {
                    i -= 1;
                }
                while i > 0 && chars[i - 1] != ' ' && chars[i - 1] != '/' {
                    i -= 1;
                }
                let (a, b) = (self.byte_idx(i), self.byte_idx(self.cursor));
                self.value.replace_range(a..b, "");
                self.cursor = i;
            }
            KeyCode::Char(c) if !ctrl => {
                let b = self.byte_idx(self.cursor);
                self.value.insert(b, c);
                self.cursor += 1;
            }
            KeyCode::Backspace => {
                if self.cursor > 0 {
                    self.cursor -= 1;
                    let b = self.byte_idx(self.cursor);
                    self.value.remove(b);
                }
            }
            KeyCode::Delete => {
                if self.cursor < self.len() {
                    let b = self.byte_idx(self.cursor);
                    self.value.remove(b);
                }
            }
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(self.len()),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.len(),
            _ => return false,
        }
        true
    }
}

pub enum InputKind {
    Rename(PathBuf),
    NewFolder,
    NewFile,
    GoTo,
    Filter,
    Connect,
    Chmod(PathBuf),
    OpenWith(Vec<PathBuf>),
    Symlink(PathBuf),
}

pub enum ConfirmAction {
    Delete(Vec<PathBuf>),
    Trash(Vec<PathBuf>),
    EmptyTrash,
}

#[derive(Clone)]
pub enum CredTarget {
    ListShares {
        host: String,
    },
    Mount {
        host: String,
        share: String,
    },
    /// Mount, with the share name typed by the user.
    MountAsk {
        host: String,
    },
}

pub struct CredForm {
    pub target: CredTarget,
    /// user, domain, password, share
    pub fields: [Input; 4],
    pub focus: usize,
}

impl CredForm {
    pub fn need_share(&self) -> bool {
        matches!(self.target, CredTarget::MountAsk { .. })
    }
    pub fn field_count(&self) -> usize {
        if self.need_share() {
            4
        } else {
            3
        }
    }
}

#[derive(Clone, PartialEq)]
pub enum MenuAction {
    Open,
    OpenWith,
    /// Start an executable file on its own (programs with windows).
    Run(PathBuf),
    /// Run an executable file inside file_killer's terminal and wait for Enter.
    RunInTerminal(PathBuf),
    /// chmod +x (for whoever can read it), so Run appears.
    MakeExecutable(PathBuf),
    Edit,
    Cut,
    Copy,
    Paste,
    Rename,
    Duplicate,
    Trash,
    Delete,
    NewFolder,
    NewFile,
    Symlink,
    Compress {
        zip: bool,
    },
    Extract,
    Bookmark(PathBuf),
    Properties(PathBuf),
    /// Terminal in `dir`: a new terminal window when `window`, else a shell inside file_killer.
    Terminal {
        dir: PathBuf,
        window: bool,
    },
    PasteInto(PathBuf),
    CopyPath(Vec<PathBuf>),
    ToggleView,
    CycleSort,
    /// A divider line; not selectable.
    Separator,
    /// Drop menu: move / copy / link dragged items into a folder, or trash them.
    DropMove {
        paths: Vec<PathBuf>,
        dest: PathBuf,
    },
    DropCopy {
        paths: Vec<PathBuf>,
        dest: PathBuf,
    },
    DropLink {
        paths: Vec<PathBuf>,
        dest: PathBuf,
    },
    DropTrash(Vec<PathBuf>),
    Cancel,
    GoTo,
    Filter,
    Options,
    Themes,
    Help,
    Quit,
    Network,
    Restore,
    EmptyTrash,
    SelectAll,
    ToggleHidden,
    Refresh,
    Unmount(usize),
    Eject(usize),
    OpenPath(PathBuf),
}

pub enum Modal {
    None,
    Input {
        kind: InputKind,
        title: String,
        input: Input,
    },
    /// `title` asks the question, `yes` names the action (F5): "Delete", never "Yes".
    Confirm {
        title: String,
        message: String,
        yes: String,
        action: ConfirmAction,
        sel: usize,
    },
    /// Command palette (F2 / Ctrl+P): every action, filtered by typing.
    Palette {
        input: Input,
        sel: usize,
    },
    Options {
        sel: usize,
    },
    Themes {
        sel: usize,
        original: usize,
    },
    Creds(CredForm),
    Props {
        path: PathBuf,
        lines: Vec<(String, String)>,
    },
    Menu {
        items: Vec<(String, MenuAction)>,
        sel: usize,
        x: u16,
        y: u16,
    },
    Help {
        scroll: u16,
    },
    /// Enter on an executable file asks: Run, Run in terminal, Open, Esc.
    RunAsk {
        path: PathBuf,
        sel: usize,
    },
    Message {
        title: String,
        text: String,
        error: bool,
    },
}

/// A mouse drag in the file panel. It becomes `active` once the pointer has
/// moved a little; `target` is the folder that would receive a drop.
#[derive(Clone)]
pub struct DragState {
    pub paths: Vec<PathBuf>,
    pub start: (u16, u16),
    pub pos: (u16, u16),
    pub active: bool,
    pub target: Option<PathBuf>,
}

pub struct JobState {
    pub label: String,
    pub done: u64,
    pub total: u64,
    pub current: String,
}

#[derive(Clone)]
pub enum NetRow {
    Rescan,
    Connect,
    Host(usize),
    Share(usize, usize),
    Mounted(usize),
}

#[derive(Clone)]
pub enum PreviewInfo {
    Text(Vec<String>),
    Binary,
    Dir { items: usize },
    Unreadable(String),
}

#[derive(Default)]
pub struct LayoutCache {
    pub options_btn: Rect,
    pub back_btn: Rect,
    pub fwd_btn: Rect,
    pub up_btn: Rect,
    pub crumbs: Vec<(Rect, PathBuf)>,
    pub sidebar: Rect,
    /// Inner area of the main panel (table header included in Files view).
    pub main: Rect,
    pub preview: Rect,
    pub modal: Rect,
    pub modal_items: Vec<(Rect, usize)>,
    pub icons_btn: Rect,
    pub details_btn: Rect,
    /// Icon-view tiles: (screen area, index into `view`).
    pub tiles: Vec<(Rect, usize)>,
    /// Screen area of the item under the cursor.
    pub cursor_rect: Rect,
}

pub const OPTION_COUNT: usize = 11;

pub struct App {
    pub cfg: Config,
    pub theme_idx: usize,
    /// The resolved colours of `theme_idx`.
    pub theme: Theme,
    /// Set by SIGUSR1: the desktop palette changed (A4).
    reload: Arc<AtomicBool>,
    pub cwd: PathBuf,
    pub entries: Vec<Entry>,
    /// Indices into `entries` that pass the filter.
    pub view: Vec<usize>,
    pub filter: String,
    pub table: TableState,
    pub marked: HashSet<PathBuf>,
    pub clipboard: Vec<PathBuf>,
    pub clip_cut: bool,
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,
    pub focus: Focus,
    pub main_view: MainView,
    pub sidebar: Vec<SideItem>,
    pub side_state: ListState,
    pub modal: Modal,
    pub status: Option<(String, bool, Instant)>,
    pub job: Option<JobState>,
    job_tx: Sender<JobMsg>,
    job_rx: Receiver<JobMsg>,
    // network
    pub hosts: Vec<SmbHost>,
    pub scanning: bool,
    pub net_status: String,
    pub net_state: ListState,
    pub mounts: Vec<MountedShare>,
    /// Plugged-in drives, in the sidebar's DRIVES section.
    pub drives: Vec<drives::Drive>,
    drives_seen: bool,
    /// The drive being ejected, shown with a spinner until udisksctl is done.
    pub ejecting: Option<PathBuf>,
    saved_creds: HashMap<String, Creds>,
    net_tx: Sender<NetMsg>,
    net_rx: Receiver<NetMsg>,
    // preview
    preview_worker: PreviewWorker,
    pub thumb: Option<ThumbResult>,
    thumb_pending: Option<ThumbKey>,
    preview_cache: Option<(PathBuf, PreviewInfo)>,
    pub imgcat_ok: bool,
    /// Where the current imgcat image should be drawn (set by the UI each frame).
    pub image_slot: Option<(Rect, ThumbKey)>,
    pub drawn_image: Option<ThumbKey>,
    pub clear_requested: bool,
    pub should_quit: bool,
    pub layout: LayoutCache,
    last_click: Option<(Instant, u16, u16)>,
    /// First visible row of the icon grid.
    pub icon_offset: usize,
    /// Icon grid size, set by the UI each frame.
    pub icon_cols: usize,
    pub icon_rows: usize,
    /// Escape sequence (OSC 52 clipboard) for the main loop to write.
    pub pending_osc: Option<String>,
    /// Watches the folder on screen so outside changes show up (watch.rs).
    watch: crate::watch::DirWatch,
    /// Items being dragged with the mouse, if any.
    pub drag: Option<DragState>,
}

fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::from("/");
    for c in p.components() {
        match c {
            Component::RootDir | Component::Prefix(_) => out = PathBuf::from("/"),
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(n) => out.push(n),
        }
    }
    out
}

fn expand_tilde(s: &str) -> PathBuf {
    if s == "~" {
        return dirs::home_dir().unwrap_or_else(|| "/".into());
    }
    if let Some(rest) = s.strip_prefix("~/") {
        return dirs::home_dir().unwrap_or_else(|| "/".into()).join(rest);
    }
    PathBuf::from(s)
}

const ARCHIVE_TAR: &[&str] = &[".tar.gz", ".tgz", ".tar.bz2", ".tbz2", ".tar.xz", ".txz", ".tar.zst", ".tar"];
const ARCHIVE_OTHER: &[&str] = &[".zip", ".7z", ".rar"];

fn archive_stem(name: &str) -> Option<(String, &'static str)> {
    let lower = name.to_lowercase();
    for ext in ARCHIVE_TAR.iter().chain(ARCHIVE_OTHER) {
        if lower.ends_with(ext) && lower.len() > ext.len() {
            return Some((name[..name.len() - ext.len()].to_string(), ext));
        }
    }
    None
}

fn has_gui() -> bool {
    cfg!(target_os = "macos") || std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some()
}

fn editor() -> String {
    std::env::var("VISUAL").or_else(|_| std::env::var("EDITOR")).unwrap_or_else(|_| {
        if fs_ops::which("nano") {
            "nano".into()
        } else {
            "vi".into()
        }
    })
}

pub const HELP: &[(&str, &str)] = &[
    ("", "Navigation"),
    ("↑/↓/←/→ j/k, PgUp/PgDn, Home/End", "Move cursor (←/→ move sideways in icon view)"),
    ("Enter / l (→ in details view)", "Open folder or file (a program asks: Run / Run in terminal / Open)"),
    ("double click", "Open folder or file"),
    ("h, Alt+↑ (← in details view)", "Parent folder"),
    ("Backspace, Alt+←", "Back"),
    ("Alt+→", "Forward"),
    ("Alt+Home", "Home folder"),
    ("Ctrl+L / F6", "Go to location"),
    ("Tab", "Switch between sidebar and main panel"),
    ("", "Selection"),
    ("Space / Insert, Ctrl+click", "Mark / unmark item"),
    ("Shift+click", "Mark a range"),
    ("drag onto a folder", "Move, copy or link there (also onto sidebar places and the path)"),
    ("Ctrl+A", "Mark all"),
    ("Esc", "Clear marks / filter"),
    ("/ or Ctrl+F", "Filter items by name"),
    ("", "Editing"),
    ("Ctrl+C / Ctrl+X / Ctrl+V", "Copy / Cut / Paste"),
    ("Ctrl+D", "Duplicate"),
    ("r (in Trash: restore)", "Rename"),
    ("F7 / F10 / Shift+N", "New folder"),
    ("Ctrl+N", "New file"),
    ("Delete", "Move to trash"),
    ("Shift+Delete", "Delete permanently"),
    ("m / right click", "Context menu (terminal here, compress, copy location…)"),
    ("", "View"),
    ("v, Ctrl+1 / Ctrl+2, ▦ ☰ buttons", "Icon view / details (text) view"),
    ("Ctrl+H / .", "Show / hide hidden files"),
    ("s / S", "Cycle sort key / reverse sort"),
    ("F3", "Toggle preview panel"),
    ("F5 / Ctrl+R", "Refresh"),
    ("i / Alt+Enter", "Properties (p inside to change permissions)"),
    ("", "Other"),
    ("Ctrl+B", "Add / remove folder in Places"),
    ("F4", "Open a shell here, inside file_killer"),
    ("Shift+F4", "Open a terminal window here"),
    ("e", "Edit file in $EDITOR"),
    ("o / F9 / ⚙ button", "Options (SMB, themes, thumbnails…)"),
    ("F1 / ?", "This help"),
    ("F2 / Ctrl+P", "Menu: every action, type to search"),
    ("1 … 9", "Jump to the 1st … 9th place in the sidebar"),
    ("Ctrl+O", "Open the selected item"),
    ("q / Ctrl+Q", "Quit"),
    ("", "Network (enable SMB in Options)"),
    ("Enter", "Host: log in & list shares · Share: log in & mount"),
    ("F5 / r", "Rescan the local network"),
    ("u", "Unmount the selected share"),
    ("e", "Eject the selected drive (sidebar)"),
];

impl App {
    pub fn new(start: PathBuf) -> Self {
        let cfg = Config::load();
        let theme_idx = theme::index_by_name(&cfg.theme);
        let (job_tx, job_rx) = mpsc::channel();
        let (net_tx, net_rx) = mpsc::channel();
        let mut app = App {
            mounts: if cfg.smb_enabled { network::existing_mounts() } else { vec![] },
            cfg,
            theme_idx,
            theme: Theme::load(theme_idx),
            reload: register_reload(),
            cwd: PathBuf::from("/"),
            entries: vec![],
            view: vec![],
            filter: String::new(),
            table: TableState::default(),
            marked: HashSet::new(),
            clipboard: vec![],
            clip_cut: false,
            back: vec![],
            forward: vec![],
            focus: Focus::Main,
            main_view: MainView::Files,
            sidebar: vec![],
            side_state: ListState::default(),
            modal: Modal::None,
            status: None,
            job: None,
            job_tx,
            job_rx,
            hosts: vec![],
            scanning: false,
            net_status: String::new(),
            net_state: ListState::default(),
            saved_creds: HashMap::new(),
            net_tx,
            drives: vec![],
            drives_seen: false,
            ejecting: None,
            net_rx,
            preview_worker: PreviewWorker::new(),
            thumb: None,
            thumb_pending: None,
            preview_cache: None,
            imgcat_ok: preview::detect_imgcat(),
            image_slot: None,
            drawn_image: None,
            clear_requested: false,
            should_quit: false,
            layout: LayoutCache::default(),
            last_click: None,
            icon_offset: 0,
            icon_cols: 1,
            icon_rows: 1,
            pending_osc: None,
            watch: crate::watch::DirWatch::new(),
            drag: None,
        };
        if app.theme_idx == theme::SYSTEM {
            theme::register_themed_app();
        }
        app.rebuild_sidebar();
        let start = normalize(&start);
        if let Err(e) = app.load(&start, None) {
            app.set_error(format!("{}: {e}", start.display()));
            let _ = app.load(Path::new("/"), None);
        }
        app
    }

    pub fn theme(&self) -> Theme {
        self.theme
    }

    pub fn set_status(&mut self, s: impl Into<String>) {
        self.status = Some((s.into(), false, Instant::now()));
    }

    pub fn set_error(&mut self, s: impl Into<String>) {
        self.status = Some((s.into(), true, Instant::now()));
    }

    fn save_cfg(&mut self) {
        self.cfg.theme = THEMES[self.theme_idx].0.to_string();
        if let Err(e) = self.cfg.save() {
            self.set_error(format!("could not save settings: {e}"));
        }
    }

    // -----------------------------------------------------------------------
    // directory handling
    // -----------------------------------------------------------------------

    fn load(&mut self, path: &Path, select: Option<&Path>) -> std::io::Result<()> {
        let mut entries = fs_ops::read_dir(path, self.cfg.show_hidden)?;
        fs_ops::sort_entries(&mut entries, self.cfg.sort_key, self.cfg.sort_reverse, self.cfg.dirs_first);
        let changed = path != self.cwd;
        self.entries = entries;
        self.cwd = path.to_path_buf();
        if changed {
            self.filter.clear();
            self.marked.clear();
            *self.table.offset_mut() = 0;
            self.icon_offset = 0;
        } else {
            self.marked.retain(|p| fs_ops::exists_nofollow(p));
        }
        self.apply_filter();
        let idx = select.and_then(|s| self.view.iter().position(|&i| self.entries[i].path == s)).unwrap_or(0);
        self.table.select(if self.view.is_empty() { None } else { Some(idx) });
        self.main_view = MainView::Files;
        self.preview_cache = None;
        self.watch.follow(path);
        Ok(())
    }

    pub fn navigate(&mut self, path: PathBuf) {
        self.navigate_select(path, None);
    }

    fn navigate_select(&mut self, path: PathBuf, select: Option<PathBuf>) {
        let path = normalize(&if path.is_absolute() { path } else { self.cwd.join(path) });
        let old = self.cwd.clone();
        let was_files = self.main_view == MainView::Files;
        match self.load(&path, select.as_deref()) {
            Ok(()) => {
                if path != old && was_files {
                    self.back.push(old);
                    self.forward.clear();
                }
            }
            Err(e) => self.set_error(format!("{}: {e}", path.display())),
        }
    }

    /// Reload after a change made outside file_killer, keeping the cursor,
    /// marks, filter and scroll, and redrawing the thumbnail if the file
    /// under the cursor changed.
    fn auto_refresh(&mut self) {
        let before = self.current().map(|e| (e.path.clone(), e.modified, e.size));
        self.refresh();
        let after = self.current().map(|e| (e.path.clone(), e.modified, e.size));
        if before != after {
            self.thumb = None;
            self.thumb_pending = None;
        }
    }

    pub fn refresh(&mut self) {
        let cur = self.current().map(|e| e.path.clone());
        let cwd = self.cwd.clone();
        let filter = self.filter.clone();
        let off = self.table.offset();
        if let Err(e) = self.load(&cwd, cur.as_deref()) {
            self.set_error(format!("{}: {e}", cwd.display()));
            // directory vanished: go to the nearest existing parent
            let mut p = cwd.clone();
            while !p.is_dir() && p.pop() {}
            let _ = self.load(&p, None);
            return;
        }
        self.filter = filter;
        self.apply_filter_keep(cur.as_deref());
        *self.table.offset_mut() = off;
    }

    fn apply_filter(&mut self) {
        let f = self.filter.to_lowercase();
        self.view = (0..self.entries.len())
            .filter(|&i| f.is_empty() || self.entries[i].name.to_lowercase().contains(&f))
            .collect();
    }

    fn apply_filter_keep(&mut self, keep: Option<&Path>) {
        self.apply_filter();
        let idx = keep
            .and_then(|s| self.view.iter().position(|&i| self.entries[i].path == s))
            .or_else(|| self.table.selected().map(|s| s.min(self.view.len().saturating_sub(1))))
            .unwrap_or(0);
        self.table.select(if self.view.is_empty() { None } else { Some(idx) });
    }

    fn select_path(&mut self, p: &Path) {
        if let Some(i) = self.view.iter().position(|&i| self.entries[i].path == p) {
            self.table.select(Some(i));
        }
    }

    pub fn current(&self) -> Option<&Entry> {
        self.table.selected().and_then(|i| self.view.get(i)).map(|&i| &self.entries[i])
    }

    /// Marked items (in display order), or the item under the cursor.
    pub fn targets(&self) -> Vec<PathBuf> {
        if !self.marked.is_empty() {
            return self
                .view
                .iter()
                .map(|&i| &self.entries[i].path)
                .filter(|p| self.marked.contains(*p))
                .cloned()
                .collect();
        }
        self.current().map(|e| vec![e.path.clone()]).unwrap_or_default()
    }

    fn move_cursor(&mut self, delta: isize) {
        if self.view.is_empty() {
            return;
        }
        let cur = self.table.selected().unwrap_or(0) as isize;
        let n = (cur + delta).clamp(0, self.view.len() as isize - 1);
        self.table.select(Some(n as usize));
    }

    /// True when the icon grid is showing.
    pub fn icons(&self) -> bool {
        self.cfg.view_mode == ViewMode::Icons && self.main_view == MainView::Files
    }

    /// How far Up/Down moves: one row of the grid, or one line.
    fn row_step(&self) -> isize {
        if self.icons() {
            self.icon_cols.max(1) as isize
        } else {
            1
        }
    }

    fn page(&self) -> isize {
        if self.icons() {
            return (self.icon_cols.max(1) * self.icon_rows.max(1)) as isize;
        }
        self.layout.main.height.saturating_sub(2).max(1) as isize
    }

    pub fn set_view(&mut self, mode: ViewMode) {
        self.cfg.view_mode = mode;
        self.save_cfg();
        self.set_status(format!("View: {}", mode.label()));
    }

    pub fn go_up(&mut self) {
        let cur = self.cwd.clone();
        if let Some(parent) = cur.parent() {
            self.navigate_select(parent.to_path_buf(), Some(cur));
        }
    }

    pub fn go_back(&mut self) {
        if self.main_view == MainView::Network {
            self.main_view = MainView::Files;
            return;
        }
        while let Some(p) = self.back.pop() {
            let old = self.cwd.clone();
            if self.load(&p, Some(&old)).is_ok() {
                self.forward.push(old);
                return;
            }
        }
        self.set_status("No previous location");
    }

    pub fn go_forward(&mut self) {
        while let Some(p) = self.forward.pop() {
            let old = self.cwd.clone();
            if self.load(&p, None).is_ok() {
                self.back.push(old);
                return;
            }
        }
        self.set_status("No next location");
    }

    pub fn in_trash(&self) -> bool {
        self.cwd == fs_ops::trash_files_dir()
    }

    /// Enter / double-click: an executable file asks how to open it first.
    fn activate(&mut self) -> Option<Action> {
        match self.current() {
            Some(e) if e.is_exec() && !self.in_trash() => {
                self.modal = Modal::RunAsk { path: e.path.clone(), sel: 0 };
                None
            }
            _ => self.open_entry(false),
        }
    }

    /// Start an executable on its own, in its folder, detached from file_killer.
    fn run_detached(&mut self, p: &Path) {
        let dir = p.parent().map(Path::to_path_buf).unwrap_or_else(|| self.cwd.clone());
        let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        match Command::new(p)
            .current_dir(&dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
        {
            Ok(_) => self.set_status(format!("Running {name}")),
            Err(e) => self.set_error(format!("{name}: {e}")),
        }
    }

    fn make_executable(&mut self, p: &Path) {
        let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let res = fs::metadata(p).and_then(|m| {
            fs::set_permissions(p, fs::Permissions::from_mode(fs_ops::with_exec(m.permissions().mode())))
        });
        match res {
            Ok(()) => {
                self.set_status(format!("{name} is executable"));
                self.refresh();
            }
            Err(e) => self.set_error(format!("chmod failed: {e}")),
        }
    }

    fn open_entry(&mut self, dirs_only: bool) -> Option<Action> {
        let e = self.current()?.clone();
        if e.is_dir {
            self.navigate(e.path);
            return None;
        }
        if dirs_only {
            return None;
        }
        self.open_file(&e.path)
    }

    fn open_file(&mut self, p: &Path) -> Option<Action> {
        // Without a graphical session, open text files in the terminal editor.
        if !has_gui() {
            if preview::text_preview(p, 1).is_some() {
                return Some(Action::Run {
                    program: editor(),
                    args: vec![p.to_string_lossy().into()],
                    cwd: self.cwd.clone(),
                });
            }
            self.set_error("No graphical session: cannot open this file type (use Open with…)");
            return None;
        }
        let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
        match Command::new(opener)
            .arg(p)
            .current_dir(&self.cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
        {
            Ok(_) => self.set_status(format!("Opening {}", p.file_name().unwrap_or_default().to_string_lossy())),
            Err(e) => self.set_error(format!("{opener}: {e}")),
        }
        None
    }

    pub fn preview_info(&mut self, e: &Entry) -> PreviewInfo {
        if let Some((p, info)) = &self.preview_cache {
            if p == &e.path {
                return info.clone();
            }
        }
        let info = if e.is_dir {
            match fs::read_dir(&e.path) {
                Ok(rd) => PreviewInfo::Dir { items: rd.count() },
                Err(err) => PreviewInfo::Unreadable(err.to_string()),
            }
        } else {
            match preview::text_preview(&e.path, 200) {
                Some(lines) => PreviewInfo::Text(lines),
                None => match fs::File::open(&e.path) {
                    Ok(_) => PreviewInfo::Binary,
                    Err(err) => PreviewInfo::Unreadable(err.to_string()),
                },
            }
        };
        self.preview_cache = Some((e.path.clone(), info.clone()));
        info
    }

    pub fn img_mode(&self) -> Option<ImgMode> {
        match self.cfg.thumb_mode {
            ThumbMode::Auto => Some(if self.imgcat_ok { ImgMode::Imgcat } else { ImgMode::Ascii }),
            ThumbMode::Imgcat => Some(ImgMode::Imgcat),
            ThumbMode::Ascii => Some(ImgMode::Ascii),
            ThumbMode::Off => None,
        }
    }

    /// True when the thumbnail for `key` is ready in `self.thumb`; otherwise requests it.
    pub fn thumb_ready(&mut self, key: &ThumbKey) -> bool {
        if self.thumb.as_ref().map(|t| &t.key) == Some(key) {
            return true;
        }
        if self.thumb_pending.as_ref() != Some(key) {
            self.preview_worker.request(key.clone());
            self.thumb_pending = Some(key.clone());
        }
        false
    }

    // -----------------------------------------------------------------------
    // sidebar
    // -----------------------------------------------------------------------

    pub fn rebuild_sidebar(&mut self) {
        let mut v = vec![SideItem::Header("Places")];
        let home = dirs::home_dir();
        if let Some(h) = &home {
            v.push(SideItem::Place { label: "Home".into(), icon: "⌂", path: h.clone(), bookmark: false });
        }
        let xdg = [
            ("Desktop", "▭", dirs::desktop_dir()),
            ("Documents", "≡", dirs::document_dir()),
            ("Downloads", "↓", dirs::download_dir()),
            ("Music", "♪", dirs::audio_dir()),
            ("Pictures", "▨", dirs::picture_dir()),
            ("Videos", "▶", dirs::video_dir()),
        ];
        for (label, icon, dir) in xdg {
            if let Some(d) = dir {
                if d.is_dir() && Some(&d) != home.as_ref() {
                    v.push(SideItem::Place { label: label.into(), icon, path: d, bookmark: false });
                }
            }
        }
        v.push(SideItem::Trash);
        if !self.cfg.bookmarks.is_empty() {
            v.push(SideItem::Header("Bookmarks"));
            for b in &self.cfg.bookmarks {
                let label =
                    b.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| b.display().to_string());
                v.push(SideItem::Place { label, icon: "★", path: b.clone(), bookmark: true });
            }
        }
        v.push(SideItem::Header("Devices"));
        v.push(SideItem::Place { label: "Root (/)".into(), icon: "▤", path: "/".into(), bookmark: false });
        if let Ok(s) = fs::read_to_string("/proc/mounts") {
            for l in s.lines() {
                let f: Vec<&str> = l.split_whitespace().collect();
                if f.len() < 3 || matches!(f[2], "cifs" | "smb3" | "autofs") {
                    continue;
                }
                let mp = f[1].replace("\\040", " ");
                if mp.starts_with("/mnt/") && !mp.contains("/file_killer/") {
                    let path = PathBuf::from(&mp);
                    let label = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(mp.clone());
                    v.push(SideItem::Place { label, icon: "▤", path, bookmark: false });
                }
            }
        }
        let drives = drives::list();
        if self.drives_seen {
            let new: Vec<&drives::Drive> =
                drives.iter().filter(|d| !self.drives.iter().any(|o| o.path == d.path)).collect();
            if let Some(d) = new.last() {
                let free = fs_ops::disk_space(&d.path).map(|(f, _)| format!(" · {} free", fs_ops::human_size(f)));
                self.set_status(format!("{} plugged in{}", d.label, free.unwrap_or_default()));
            }
        }
        self.drives = drives;
        self.drives_seen = true;
        if !self.drives.is_empty() {
            v.push(SideItem::Header("Drives"));
            for i in 0..self.drives.len() {
                v.push(SideItem::Drive(i));
                v.push(SideItem::DriveSpace(i));
            }
        }
        if self.cfg.smb_enabled {
            v.push(SideItem::Header("Network"));
            v.push(SideItem::Network);
            for i in 0..self.mounts.len() {
                v.push(SideItem::Mount(i));
            }
        }
        self.sidebar = v;
        let sel = self.side_state.selected().unwrap_or(1).min(self.sidebar.len() - 1);
        let sel = if self.sidebar[sel].selectable() { sel } else { sel + 1 };
        self.side_state.select(Some(sel.min(self.sidebar.len() - 1)));
    }

    pub fn side_item_path(&self, it: &SideItem) -> Option<PathBuf> {
        match it {
            SideItem::Place { path, .. } => Some(path.clone()),
            SideItem::Trash => Some(fs_ops::trash_files_dir()),
            SideItem::Mount(i) => self.mounts.get(*i).map(|m| m.path.clone()),
            SideItem::Drive(i) | SideItem::DriveSpace(i) => self.drives.get(*i).map(|d| d.path.clone()),
            _ => None,
        }
    }

    fn side_move(&mut self, delta: isize) {
        let n = self.sidebar.len() as isize;
        let mut i = self.side_state.selected().unwrap_or(0) as isize;
        loop {
            i += delta;
            if i < 0 || i >= n {
                return;
            }
            if self.sidebar[i as usize].selectable() {
                self.side_state.select(Some(i as usize));
                return;
            }
        }
    }

    fn side_activate(&mut self, idx: usize) {
        let Some(item) = self.sidebar.get(idx).cloned() else { return };
        match item {
            SideItem::Header(_) | SideItem::DriveSpace(_) => {}
            SideItem::Network => {
                self.main_view = MainView::Network;
                self.focus = Focus::Main;
                if self.net_state.selected().is_none() {
                    self.net_state.select(Some(0));
                }
                if self.hosts.is_empty() && !self.scanning {
                    self.start_scan();
                }
            }
            SideItem::Trash => {
                let t = fs_ops::trash_files_dir();
                let _ = fs::create_dir_all(&t);
                let _ = fs::create_dir_all(fs_ops::trash_root().join("info"));
                self.navigate(t);
                self.focus = Focus::Main;
            }
            other => {
                if let Some(p) = self.side_item_path(&other) {
                    self.navigate(p);
                    self.focus = Focus::Main;
                }
            }
        }
    }

    fn sidebar_key(&mut self, k: KeyEvent) {
        match k.code {
            KeyCode::Up | KeyCode::Char('k') => self.side_move(-1),
            KeyCode::Down | KeyCode::Char('j') => self.side_move(1),
            KeyCode::Home => {
                self.side_state.select(Some(0));
                self.side_move(1);
            }
            KeyCode::End => {
                self.side_state.select(Some(self.sidebar.len()));
                self.side_move(-1);
            }
            KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') => {
                if let Some(i) = self.side_state.selected() {
                    self.side_activate(i);
                }
            }
            KeyCode::Char('e') => {
                if let Some(SideItem::Drive(i)) = self.side_state.selected().and_then(|i| self.sidebar.get(i)).cloned()
                {
                    self.eject(i);
                }
            }
            KeyCode::Char('u') => {
                if let Some(SideItem::Mount(i)) = self.side_state.selected().and_then(|i| self.sidebar.get(i)).cloned()
                {
                    self.unmount(i);
                }
            }
            KeyCode::Delete => {
                if let Some(SideItem::Place { path, bookmark: true, .. }) =
                    self.side_state.selected().and_then(|i| self.sidebar.get(i)).cloned()
                {
                    self.toggle_bookmark(path);
                }
            }
            KeyCode::Esc => self.focus = Focus::Main,
            _ => {}
        }
    }

    /// Sidebar entries that get the numbers 1…9 (A1).
    pub fn side_numbered(&self) -> Vec<usize> {
        (0..self.sidebar.len()).filter(|&i| self.sidebar[i].selectable()).take(9).collect()
    }

    fn side_jump(&mut self, n: usize) {
        if let Some(&i) = self.side_numbered().get(n) {
            self.side_state.select(Some(i));
            self.side_activate(i);
        }
    }

    /// Everything the command palette offers: (label, key, action),
    /// filtered so every word of `query` appears in the label.
    pub fn palette_items(&self, query: &str) -> Vec<(String, &'static str, MenuAction)> {
        let cwd = self.cwd.clone();
        let cur = self.current().cloned();
        let window = terminal_window_available();
        let mut v: Vec<(String, &'static str, MenuAction)> = Vec::new();
        let mut add = |l: &str, k: &'static str, a: MenuAction| v.push((l.to_string(), k, a));
        if let Some(e) = cur.as_ref().filter(|_| !self.in_trash()) {
            if e.is_exec() {
                add("Run", "", MenuAction::Run(e.path.clone()));
                add("Run in terminal", "", MenuAction::RunInTerminal(e.path.clone()));
            } else if fs_ops::runnable(e) {
                add("Make executable", "", MenuAction::MakeExecutable(e.path.clone()));
            }
        }
        if cur.is_some() {
            add("Open", "⏎", MenuAction::Open);
            add("Open with…", "", MenuAction::OpenWith);
            add("Edit in $EDITOR", "e", MenuAction::Edit);
            add("Rename…", "r", MenuAction::Rename);
            add("Copy", "Ctrl+C", MenuAction::Copy);
            add("Cut", "Ctrl+X", MenuAction::Cut);
            add("Duplicate", "Ctrl+D", MenuAction::Duplicate);
            add("Copy location", "", MenuAction::CopyPath(self.targets()));
            add("Create symlink…", "", MenuAction::Symlink);
            add("Compress to .tar.gz", "", MenuAction::Compress { zip: false });
            if fs_ops::which("zip") {
                add("Compress to .zip", "", MenuAction::Compress { zip: true });
            }
            if cur.as_ref().is_some_and(|e| !e.is_dir && archive_stem(&e.name).is_some()) {
                add("Extract here", "", MenuAction::Extract);
            }
            add("Move to trash", "Del", MenuAction::Trash);
            add("Delete permanently", "Shift+Del", MenuAction::Delete);
            if let Some(e) = &cur {
                add("Properties", "i", MenuAction::Properties(e.path.clone()));
            }
        }
        if !self.clipboard.is_empty() {
            add("Paste", "Ctrl+V", MenuAction::Paste);
        }
        if self.in_trash() {
            add("Restore from trash", "r", MenuAction::Restore);
            add("Empty trash", "", MenuAction::EmptyTrash);
        }
        add("New folder…", "F7", MenuAction::NewFolder);
        add("New file…", "Ctrl+N", MenuAction::NewFile);
        if window {
            add("Open terminal here", "Shift+F4", MenuAction::Terminal { dir: cwd.clone(), window: true });
        }
        add(
            if window { "Open terminal here (in file_killer)" } else { "Open terminal here" },
            "F4",
            MenuAction::Terminal { dir: cwd.clone(), window: false },
        );
        add("Select all", "Ctrl+A", MenuAction::SelectAll);
        add("Filter…", "/", MenuAction::Filter);
        add("Go to location…", "Ctrl+L", MenuAction::GoTo);
        add("Toggle icons / details view", "v", MenuAction::ToggleView);
        add("Sort by next column", "s", MenuAction::CycleSort);
        add("Show / hide hidden files", "Ctrl+H", MenuAction::ToggleHidden);
        add("Refresh", "F5", MenuAction::Refresh);
        add("Add folder to Places", "Ctrl+B", MenuAction::Bookmark(cwd.clone()));
        add("Folder properties", "", MenuAction::Properties(cwd));
        add("Network (SMB)", "", MenuAction::Network);
        add("Options", "o", MenuAction::Options);
        add("Theme…", "", MenuAction::Themes);
        add("Help", "F1", MenuAction::Help);
        add("Quit", "q", MenuAction::Quit);
        let words: Vec<String> = query.to_lowercase().split_whitespace().map(String::from).collect();
        v.retain(|(l, _, _)| {
            let l = l.to_lowercase();
            words.iter().all(|w| l.contains(w.as_str()))
        });
        v
    }

    fn toggle_bookmark(&mut self, p: PathBuf) {
        if let Some(i) = self.cfg.bookmarks.iter().position(|b| b == &p) {
            self.cfg.bookmarks.remove(i);
            self.set_status(format!("Removed {} from Places", p.display()));
        } else {
            self.cfg.bookmarks.push(p.clone());
            self.set_status(format!("Added {} to Places", p.display()));
        }
        self.save_cfg();
        self.rebuild_sidebar();
    }

    // -----------------------------------------------------------------------
    // background events
    // -----------------------------------------------------------------------

    pub fn tick(&mut self) {
        let due = self.watch.poll();
        if due.mounts {
            if self.cfg.smb_enabled {
                self.mounts = network::existing_mounts();
            }
            self.rebuild_sidebar();
        }
        if due.folder && self.main_view == MainView::Files {
            self.auto_refresh();
        }
        if self.reload.swap(false, Ordering::Relaxed) && self.theme_idx == theme::SYSTEM {
            self.theme = Theme::load(theme::SYSTEM);
            self.set_status("Desktop colours changed — file_killer now matches them");
        }
        while let Ok(m) = self.job_rx.try_recv() {
            match m {
                JobMsg::Progress { label, done, total, current } => {
                    self.job = Some(JobState { label, done, total, current });
                }
                JobMsg::Finished { label, errors, select } => {
                    self.job = None;
                    if self.main_view == MainView::Files {
                        self.refresh();
                    }
                    if let Some(p) = select {
                        self.select_path(&p);
                    }
                    if errors.is_empty() {
                        self.set_status(format!("{label}: done"));
                    } else {
                        let mut text = errors.iter().take(20).cloned().collect::<Vec<_>>().join("\n");
                        if errors.len() > 20 {
                            text.push_str(&format!("\n… and {} more", errors.len() - 20));
                        }
                        self.modal =
                            Modal::Message { title: format!("{label}: {} error(s)", errors.len()), text, error: true };
                    }
                }
            }
        }
        while let Ok(m) = self.net_rx.try_recv() {
            self.on_net_msg(m);
        }
        while let Ok(r) = self.preview_worker.rx.try_recv() {
            if self.thumb_pending.as_ref() == Some(&r.key) {
                self.thumb_pending = None;
            }
            self.thumb = Some(r);
        }
        if let Some((_, _, t)) = &self.status {
            if t.elapsed() > Duration::from_secs(6) {
                self.status = None;
            }
        }
    }

    fn on_net_msg(&mut self, m: NetMsg) {
        match m {
            NetMsg::Status(s) => self.net_status = s,
            NetMsg::Host(h) => match self.hosts.iter_mut().find(|x| x.addr == h.addr) {
                Some(x) => {
                    if h.name.is_some() {
                        x.name = h.name;
                    }
                }
                None => self.hosts.push(h),
            },
            NetMsg::Shares { addr, result } => {
                if !self.hosts.iter().any(|h| h.addr == addr) {
                    self.hosts.push(SmbHost {
                        addr: addr.clone(),
                        name: None,
                        shares: vec![],
                        share_status: String::new(),
                    });
                }
                let h = self.hosts.iter_mut().find(|h| h.addr == addr).expect("inserted above");
                match result {
                    Ok(v) => {
                        h.share_status =
                            if v.is_empty() { "no shares visible – select to log in".into() } else { String::new() };
                        h.shares = v;
                    }
                    Err(e) => h.share_status = e,
                }
            }
            NetMsg::ScanDone => self.scanning = false,
            NetMsg::Mounted(Ok(m)) => {
                self.set_status(format!("Mounted //{}/{} at {}", m.host, m.share, m.path.display()));
                let path = m.path.clone();
                if !self.mounts.iter().any(|x| x.path == m.path) {
                    self.mounts.push(m);
                }
                self.net_status = "Mounted.".into();
                self.rebuild_sidebar();
                self.navigate(path);
                self.focus = Focus::Main;
            }
            NetMsg::Mounted(Err(e)) => {
                self.net_status = "Mount failed.".into();
                self.modal = Modal::Message { title: "Could not mount share".into(), text: e, error: true };
            }
            NetMsg::Unmounted(Ok(p)) => {
                self.mounts.retain(|m| m.path != p);
                self.rebuild_sidebar();
                self.set_status(format!("Unmounted {}", p.display()));
                if self.cwd.starts_with(&p) {
                    self.navigate(dirs::home_dir().unwrap_or_else(|| "/".into()));
                }
            }
            NetMsg::Unmounted(Err(e)) => self.set_error(format!("Unmount failed: {e}")),
            NetMsg::Ejected(Ok(msg)) => {
                self.ejecting = None;
                self.rebuild_sidebar();
                self.set_status(msg);
            }
            NetMsg::Ejected(Err(e)) => {
                self.ejecting = None;
                self.set_error(e);
            }
        }
    }

    // -----------------------------------------------------------------------
    // network view
    // -----------------------------------------------------------------------

    pub fn net_rows(&self) -> Vec<NetRow> {
        let mut rows = vec![NetRow::Rescan, NetRow::Connect];
        for i in 0..self.mounts.len() {
            rows.push(NetRow::Mounted(i));
        }
        for (hi, h) in self.hosts.iter().enumerate() {
            rows.push(NetRow::Host(hi));
            for si in 0..h.shares.len() {
                rows.push(NetRow::Share(hi, si));
            }
        }
        rows
    }

    fn start_scan(&mut self) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        self.hosts.clear();
        self.net_status = "Starting scan…".into();
        network::start_scan(self.net_tx.clone());
    }

    fn cred_form(&self, target: CredTarget, host: &str) -> CredForm {
        let saved = self.saved_creds.get(host).cloned().unwrap_or_else(|| Creds {
            user: std::env::var("USER").unwrap_or_default(),
            domain: "WORKGROUP".into(),
            password: String::new(),
        });
        let fields =
            [Input::new(&saved.user), Input::new(&saved.domain), Input::new(&saved.password), Input::default()];
        let focus = if saved.password.is_empty() && !saved.user.is_empty() { 2 } else { 0 };
        let focus = if matches!(target, CredTarget::MountAsk { .. }) { 3 } else { focus };
        CredForm { target, fields, focus }
    }

    fn find_mount(&self, host: &SmbHost, share: &str) -> Option<PathBuf> {
        self.mounts
            .iter()
            .find(|m| {
                m.share.eq_ignore_ascii_case(share)
                    && (m.host.eq_ignore_ascii_case(&host.addr)
                        || host.name.as_deref().map(|n| m.host.eq_ignore_ascii_case(n)).unwrap_or(false))
            })
            .map(|m| m.path.clone())
    }

    fn net_activate(&mut self, idx: usize) {
        let rows = self.net_rows();
        let Some(row) = rows.get(idx).cloned() else { return };
        match row {
            NetRow::Rescan => self.start_scan(),
            NetRow::Connect => {
                self.modal = Modal::Input {
                    kind: InputKind::Connect,
                    title: "Connect to server (smb://host/share)".into(),
                    input: Input::new("smb://"),
                }
            }
            NetRow::Mounted(i) => {
                if let Some(m) = self.mounts.get(i) {
                    let p = m.path.clone();
                    self.navigate(p);
                }
            }
            NetRow::Host(hi) => {
                let h = &self.hosts[hi];
                let target = if fs_ops::which("smbclient") {
                    CredTarget::ListShares { host: h.addr.clone() }
                } else {
                    CredTarget::MountAsk { host: h.addr.clone() }
                };
                self.modal = Modal::Creds(self.cred_form(target, &h.addr.clone()));
            }
            NetRow::Share(hi, si) => {
                let h = &self.hosts[hi];
                let share = h.shares[si].name.clone();
                if let Some(p) = self.find_mount(h, &share) {
                    self.navigate(p);
                    return;
                }
                let host = h.addr.clone();
                self.modal = Modal::Creds(self.cred_form(CredTarget::Mount { host: host.clone(), share }, &host));
            }
        }
    }

    /// Eject a plugged-in drive (unmount, then power off) in the background.
    fn eject(&mut self, i: usize) {
        let Some(d) = self.drives.get(i).cloned() else { return };
        if !drives::can_eject() {
            self.set_error("Can't eject here: udisksctl (udisks2) isn't installed");
            return;
        }
        if self.ejecting.is_some() {
            return;
        }
        // Don't keep the drive busy ourselves.
        if self.cwd.starts_with(&d.path) {
            self.navigate(dirs::home_dir().unwrap_or_else(|| "/".into()));
        }
        self.set_status(format!("Ejecting {}…", d.label));
        self.ejecting = Some(d.path.clone());
        drives::spawn_eject(d, self.net_tx.clone());
    }

    fn unmount(&mut self, i: usize) {
        if let Some(m) = self.mounts.get(i).cloned() {
            if self.cwd.starts_with(&m.path) {
                // leave the share first so it is not busy
                let home = dirs::home_dir().unwrap_or_else(|| "/".into());
                self.navigate(home);
            }
            self.set_status(format!("Unmounting {}…", m.label()));
            network::spawn_unmount(m, self.net_tx.clone());
        }
    }

    fn net_key(&mut self, k: KeyEvent) {
        let n = self.net_rows().len();
        let sel = self.net_state.selected().unwrap_or(0);
        match k.code {
            KeyCode::Up | KeyCode::Char('k') => self.net_state.select(Some(sel.saturating_sub(1))),
            KeyCode::Down | KeyCode::Char('j') => self.net_state.select(Some((sel + 1).min(n.saturating_sub(1)))),
            KeyCode::Home => self.net_state.select(Some(0)),
            KeyCode::End => self.net_state.select(Some(n.saturating_sub(1))),
            KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') => self.net_activate(sel),
            KeyCode::F(5) | KeyCode::Char('r') => self.start_scan(),
            KeyCode::Char('u') => {
                if let Some(NetRow::Mounted(i)) = self.net_rows().get(sel).cloned() {
                    self.unmount(i);
                }
            }
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Left | KeyCode::Char('h') => {
                self.main_view = MainView::Files;
            }
            _ => {}
        }
    }

    // -----------------------------------------------------------------------
    // file operations
    // -----------------------------------------------------------------------

    fn start_job(&mut self, label: &str) {
        self.job = Some(JobState { label: label.into(), done: 0, total: 1, current: String::new() });
    }

    fn copy_to_clipboard(&mut self, cut: bool) {
        let t = self.targets();
        if t.is_empty() {
            return;
        }
        self.set_status(format!("{} {} item(s)", if cut { "Cut" } else { "Copied" }, t.len()));
        self.clipboard = t;
        self.clip_cut = cut;
        self.marked.clear();
    }

    fn paste(&mut self) {
        let dest = self.cwd.clone();
        self.paste_into(dest);
    }

    fn paste_into(&mut self, dest: PathBuf) {
        if self.clipboard.is_empty() {
            self.set_status("Clipboard is empty");
            return;
        }
        let src = self.clipboard.clone();
        let mv = self.clip_cut;
        fs_ops::spawn_transfer(src, dest, mv, self.job_tx.clone());
        self.start_job(if mv { "Moving" } else { "Copying" });
        if mv {
            self.clipboard.clear();
            self.clip_cut = false;
        }
    }

    fn duplicate(&mut self) {
        let t = self.targets();
        if t.is_empty() {
            return;
        }
        fs_ops::spawn_transfer(t, self.cwd.clone(), false, self.job_tx.clone());
        self.start_job("Duplicating");
        self.marked.clear();
    }

    fn trash(&mut self) {
        let t = self.targets();
        if t.is_empty() {
            return;
        }
        if self.in_trash() {
            return self.delete_permanently();
        }
        if self.cfg.confirm_trash {
            self.modal = Modal::Confirm {
                title: format!("Move {} to the trash?", describe(&t)),
                message: "You can restore it from Trash later.".into(),
                yes: "Move to trash".into(),
                action: ConfirmAction::Trash(t),
                sel: 0,
            };
        } else {
            self.do_trash(t);
        }
    }

    fn do_trash(&mut self, t: Vec<PathBuf>) {
        fs_ops::spawn_trash(t, self.job_tx.clone());
        self.start_job("Moving to trash");
        self.marked.clear();
    }

    fn delete_permanently(&mut self) {
        let t = self.targets();
        if t.is_empty() {
            return;
        }
        self.modal = Modal::Confirm {
            title: format!("Delete {}?", describe(&t)),
            message: "This deletes permanently; it can't be undone. Use Del to move to the trash instead.".into(),
            yes: "Delete".into(),
            action: ConfirmAction::Delete(t),
            sel: 0,
        };
    }

    fn restore(&mut self) {
        if !self.in_trash() {
            return;
        }
        let t = self.targets();
        if t.is_empty() {
            return;
        }
        fs_ops::spawn_restore(t, self.job_tx.clone());
        self.start_job("Restoring");
        self.marked.clear();
    }

    fn rename_prompt(&mut self) {
        let Some(e) = self.current().cloned() else { return };
        let mut input = Input::new(&e.name);
        if !e.is_dir {
            if let Some(dot) = e.name.rfind('.').filter(|&i| i > 0) {
                input.cursor = e.name[..dot].chars().count();
            }
        }
        self.modal = Modal::Input { kind: InputKind::Rename(e.path), title: "Rename".into(), input };
    }

    fn compress(&mut self, zip: bool) {
        let t = self.targets();
        if t.is_empty() {
            return;
        }
        let tool = if zip { "zip" } else { "tar" };
        if !fs_ops::which(tool) {
            self.set_error(format!("'{tool}' is not installed"));
            return;
        }
        let base = if t.len() == 1 {
            t[0].file_name().unwrap_or_default().to_string_lossy().into_owned()
        } else {
            "Archive".into()
        };
        let ext = if zip { "zip" } else { "tar.gz" };
        let dest = fs_ops::unique_dest(&self.cwd, format!("{base}.{ext}").as_ref());
        let names: Vec<_> = t.iter().filter_map(|p| p.file_name().map(|n| n.to_os_string())).collect();
        let mut cmd = Command::new(tool);
        cmd.current_dir(&self.cwd);
        if zip {
            cmd.arg("-qr").arg(&dest).arg("--").args(&names);
        } else {
            cmd.arg("-czf").arg(&dest).arg("--").args(&names);
        }
        fs_ops::spawn_command("Compressing".into(), cmd, Some(dest), self.job_tx.clone());
        self.start_job("Compressing");
        self.marked.clear();
    }

    fn extract(&mut self) {
        let Some(e) = self.current().cloned() else { return };
        let Some((stem, ext)) = archive_stem(&e.name) else {
            self.set_error("Not a supported archive");
            return;
        };
        let dest = fs_ops::unique_dest(&self.cwd, stem.as_ref());
        let mut cmd;
        if ARCHIVE_TAR.contains(&ext) {
            cmd = Command::new("tar");
            cmd.arg("-xf").arg(&e.path).arg("-C").arg(&dest);
        } else if ext == ".zip" && fs_ops::which("unzip") {
            cmd = Command::new("unzip");
            cmd.arg("-q").arg(&e.path).arg("-d").arg(&dest);
        } else if ext == ".zip" || ext == ".7z" {
            let tool = if fs_ops::which("7z") {
                "7z"
            } else if fs_ops::which("7za") {
                "7za"
            } else {
                "bsdtar"
            };
            cmd = Command::new(tool);
            if tool == "bsdtar" {
                cmd.arg("-xf").arg(&e.path).arg("-C").arg(&dest);
            } else {
                cmd.arg("x").arg("-y").arg(format!("-o{}", dest.display())).arg(&e.path);
            }
        } else {
            cmd = Command::new("unrar");
            cmd.arg("x").arg("-o-").arg(&e.path).arg(format!("{}/", dest.display()));
        }
        if let Err(err) = fs::create_dir(&dest) {
            self.set_error(format!("{}: {err}", dest.display()));
            return;
        }
        fs_ops::spawn_command(format!("Extracting {}", e.name), cmd, Some(dest), self.job_tx.clone());
        self.start_job("Extracting");
    }

    fn properties(&mut self, path: PathBuf) {
        let lmeta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) => {
                self.set_error(format!("{}: {e}", path.display()));
                return;
            }
        };
        let meta = fs::metadata(&path).unwrap_or_else(|_| lmeta.clone());
        let mut lines = Vec::new();
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into());
        lines.push(("Name".into(), name));
        let kind = if lmeta.file_type().is_symlink() {
            format!("Symbolic link → {}", fs::read_link(&path).map(|t| t.display().to_string()).unwrap_or_default())
        } else if meta.is_dir() {
            "Folder".into()
        } else if meta.permissions().mode() & 0o111 != 0 {
            "Executable file".into()
        } else {
            let ext = path.extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default();
            if ext.is_empty() {
                "File".into()
            } else {
                format!("{ext} file")
            }
        };
        lines.push(("Type".into(), kind));
        lines.push(("Location".into(), path.parent().map(|p| p.display().to_string()).unwrap_or_default()));
        if meta.is_dir() {
            let (size, files, dirs, capped) = fs_ops::dir_stats(&path, 200_000);
            lines.push((
                "Size".into(),
                format!(
                    "{}{} ({} files, {} folders)",
                    if capped { "> " } else { "" },
                    fs_ops::human_size(size),
                    files,
                    dirs
                ),
            ));
        } else {
            lines.push(("Size".into(), format!("{} ({} bytes)", fs_ops::human_size(meta.len()), meta.len())));
        }
        lines.push(("Modified".into(), fs_ops::format_time(meta.modified().ok())));
        lines.push(("Accessed".into(), fs_ops::format_time(meta.accessed().ok())));
        if let Ok(c) = meta.created() {
            lines.push(("Created".into(), fs_ops::format_time(Some(c))));
        }
        let mode = meta.permissions().mode();
        lines.push((
            "Permissions".into(),
            format!(
                "{} ({:o})",
                fs_ops::format_mode(mode, meta.is_dir(), lmeta.file_type().is_symlink()),
                mode & 0o7777
            ),
        ));
        if let Some((u, g)) = fs_ops::owner(&path) {
            lines.push(("Owner".into(), format!("{} : {}", fs_ops::user_name(u), fs_ops::group_name(g))));
        }
        if fs_ops::is_in_trash(&path) {
            if let Some(o) = fs_ops::trash_original_path(&path) {
                lines.push(("Original path".into(), o.display().to_string()));
            }
            if let Some(d) = fs_ops::trash_deletion_date(&path) {
                lines.push(("Deleted".into(), d));
            }
        }
        if let Some((free, total)) = fs_ops::disk_space(&path) {
            lines.push(("Disk".into(), format!("{} free of {}", fs_ops::human_size(free), fs_ops::human_size(total))));
        }
        self.modal = Modal::Props { path, lines };
    }

    fn context_menu(&mut self, on_entry: bool, x: u16, y: u16) {
        let mut items: Vec<(String, MenuAction)> = Vec::new();
        let sep = |items: &mut Vec<(String, MenuAction)>| items.push((String::new(), MenuAction::Separator));
        let in_trash = self.in_trash();
        let window_term = terminal_window_available();
        let entry = if on_entry { self.current().cloned() } else { None };
        if let Some(e) = &entry {
            let n = self.targets().len();
            let many = if n > 1 { format!(" ({n} items)") } else { String::new() };
            if e.is_exec() && !in_trash {
                items.push(("Run".into(), MenuAction::Run(e.path.clone())));
                items.push(("Run in terminal".into(), MenuAction::RunInTerminal(e.path.clone())));
            }
            items.push(("Open".into(), MenuAction::Open));
            items.push(("Open with…".into(), MenuAction::OpenWith));
            if !e.is_dir {
                items.push(("Edit in $EDITOR".into(), MenuAction::Edit));
            }
            if !in_trash && fs_ops::runnable(e) {
                items.push(("Make executable".into(), MenuAction::MakeExecutable(e.path.clone())));
            }
            if e.is_dir && !in_trash {
                sep(&mut items);
                if window_term {
                    items.push((
                        "Open terminal here".into(),
                        MenuAction::Terminal { dir: e.path.clone(), window: true },
                    ));
                    items.push((
                        "Open terminal here (in file_killer)".into(),
                        MenuAction::Terminal { dir: e.path.clone(), window: false },
                    ));
                } else {
                    items.push((
                        "Open terminal here".into(),
                        MenuAction::Terminal { dir: e.path.clone(), window: false },
                    ));
                }
            }
            sep(&mut items);
            if in_trash {
                items.push((format!("Restore{many}"), MenuAction::Restore));
                items.push((format!("Delete permanently{many}"), MenuAction::Delete));
            } else {
                items.push((format!("Cut{many}"), MenuAction::Cut));
                items.push((format!("Copy{many}"), MenuAction::Copy));
                if !self.clipboard.is_empty() {
                    if e.is_dir {
                        items.push(("Paste into this folder".into(), MenuAction::PasteInto(e.path.clone())));
                    } else {
                        items.push(("Paste".into(), MenuAction::Paste));
                    }
                }
                items.push(("Copy location".into(), MenuAction::CopyPath(self.targets())));
                sep(&mut items);
                items.push(("Rename…".into(), MenuAction::Rename));
                items.push((format!("Duplicate{many}"), MenuAction::Duplicate));
                items.push(("Create symlink…".into(), MenuAction::Symlink));
                sep(&mut items);
                items.push((format!("Compress to .tar.gz{many}"), MenuAction::Compress { zip: false }));
                if fs_ops::which("zip") {
                    items.push((format!("Compress to .zip{many}"), MenuAction::Compress { zip: true }));
                }
                if !e.is_dir && archive_stem(&e.name).is_some() {
                    items.push(("Extract here".into(), MenuAction::Extract));
                }
                sep(&mut items);
                items.push((format!("Move to trash{many}"), MenuAction::Trash));
                items.push((format!("Delete permanently{many}"), MenuAction::Delete));
                if e.is_dir {
                    sep(&mut items);
                    let label =
                        if self.cfg.bookmarks.contains(&e.path) { "Remove from Places" } else { "Add to Places" };
                    items.push((label.into(), MenuAction::Bookmark(e.path.clone())));
                }
            }
            sep(&mut items);
            items.push(("Properties".into(), MenuAction::Properties(e.path.clone())));
        } else {
            if !in_trash {
                if !self.clipboard.is_empty() {
                    items.push((format!("Paste {} item(s)", self.clipboard.len()), MenuAction::Paste));
                }
                items.push(("New folder…".into(), MenuAction::NewFolder));
                items.push(("New file…".into(), MenuAction::NewFile));
                sep(&mut items);
            }
            let cwd = self.cwd.clone();
            if window_term {
                items.push(("Open terminal here".into(), MenuAction::Terminal { dir: cwd.clone(), window: true }));
                items.push((
                    "Open terminal here (in file_killer)".into(),
                    MenuAction::Terminal { dir: cwd.clone(), window: false },
                ));
            } else {
                items.push(("Open terminal here".into(), MenuAction::Terminal { dir: cwd.clone(), window: false }));
            }
            sep(&mut items);
            items.push(("Select all".into(), MenuAction::SelectAll));
            items.push((
                match self.cfg.view_mode {
                    ViewMode::Icons => "View as details (text)",
                    ViewMode::Details => "View as icons",
                }
                .into(),
                MenuAction::ToggleView,
            ));
            items.push((format!("Sort by: {} ▸", self.cfg.sort_key.label()), MenuAction::CycleSort));
            items.push((
                if self.cfg.show_hidden { "Hide hidden files" } else { "Show hidden files" }.into(),
                MenuAction::ToggleHidden,
            ));
            items.push(("Refresh".into(), MenuAction::Refresh));
            sep(&mut items);
            if in_trash {
                items.push(("Empty trash".into(), MenuAction::EmptyTrash));
            } else {
                let label = if self.cfg.bookmarks.contains(&cwd) {
                    "Remove folder from Places"
                } else {
                    "Add folder to Places"
                };
                items.push((label.into(), MenuAction::Bookmark(cwd.clone())));
            }
            items.push(("Copy location".into(), MenuAction::CopyPath(vec![cwd.clone()])));
            items.push(("Folder properties".into(), MenuAction::Properties(cwd)));
        }
        self.open_menu(items, x, y);
    }

    /// Show a context menu, dropping leading, trailing and doubled separators.
    fn open_menu(&mut self, items: Vec<(String, MenuAction)>, x: u16, y: u16) {
        let mut clean: Vec<(String, MenuAction)> = Vec::new();
        for it in items {
            let is_sep = it.1 == MenuAction::Separator;
            if is_sep && clean.last().is_none_or(|l| l.1 == MenuAction::Separator) {
                continue;
            }
            clean.push(it);
        }
        while clean.last().is_some_and(|l| l.1 == MenuAction::Separator) {
            clean.pop();
        }
        if !clean.is_empty() {
            self.modal = Modal::Menu { items: clean, sel: 0, x, y };
        }
    }

    fn run_menu(&mut self, a: MenuAction) -> Option<Action> {
        self.modal = Modal::None;
        match a {
            MenuAction::Open => return self.open_entry(false),
            MenuAction::Run(p) => self.run_detached(&p),
            MenuAction::RunInTerminal(p) => return Some(run_in_terminal(&p)),
            MenuAction::MakeExecutable(p) => self.make_executable(&p),
            MenuAction::OpenWith => {
                let t = self.targets();
                if !t.is_empty() {
                    self.modal = Modal::Input {
                        kind: InputKind::OpenWith(t),
                        title: "Open with (command)".into(),
                        input: Input::default(),
                    };
                }
            }
            MenuAction::Edit => {
                if let Some(e) = self.current() {
                    return Some(Action::Run {
                        program: editor(),
                        args: vec![e.path.to_string_lossy().into()],
                        cwd: self.cwd.clone(),
                    });
                }
            }
            MenuAction::Cut => self.copy_to_clipboard(true),
            MenuAction::Copy => self.copy_to_clipboard(false),
            MenuAction::Paste => self.paste(),
            MenuAction::Rename => self.rename_prompt(),
            MenuAction::Duplicate => self.duplicate(),
            MenuAction::Trash => self.trash(),
            MenuAction::Delete => self.delete_permanently(),
            MenuAction::NewFolder => self.new_prompt(true),
            MenuAction::NewFile => self.new_prompt(false),
            MenuAction::Symlink => {
                if let Some(e) = self.current().cloned() {
                    self.modal = Modal::Input {
                        kind: InputKind::Symlink(e.path),
                        title: "Symlink name".into(),
                        input: Input::new(&format!("{} (link)", e.name)),
                    };
                }
            }
            MenuAction::Compress { zip } => self.compress(zip),
            MenuAction::Extract => self.extract(),
            MenuAction::Bookmark(p) => self.toggle_bookmark(p),
            MenuAction::Properties(p) => self.properties(p),
            MenuAction::Terminal { dir, window } => return self.open_terminal(dir, window),
            MenuAction::PasteInto(dir) => self.paste_into(dir),
            MenuAction::CopyPath(paths) => self.copy_location(&paths),
            MenuAction::ToggleView => self.set_view(self.cfg.view_mode.toggle()),
            MenuAction::CycleSort => {
                self.cfg.sort_key = self.cfg.sort_key.next();
                self.resort();
            }
            MenuAction::Separator | MenuAction::Cancel => {}
            MenuAction::DropMove { paths, dest } => {
                fs_ops::spawn_transfer(paths, dest, true, self.job_tx.clone());
                self.start_job("Moving");
                self.marked.clear();
            }
            MenuAction::DropCopy { paths, dest } => {
                fs_ops::spawn_transfer(paths, dest, false, self.job_tx.clone());
                self.start_job("Copying");
                self.marked.clear();
            }
            MenuAction::DropLink { paths, dest } => {
                let mut errors = Vec::new();
                for p in &paths {
                    let link = fs_ops::unique_dest(&dest, p.file_name().unwrap_or_default());
                    if let Err(e) = std::os::unix::fs::symlink(p, &link) {
                        errors.push(format!("{}: {e}", p.display()));
                    }
                }
                self.marked.clear();
                self.refresh();
                match errors.first() {
                    None => self.set_status(format!("Linked {} in {}", describe(&paths), dest.display())),
                    Some(e) => self.set_error(format!("Couldn't create the link: {e}")),
                }
            }
            MenuAction::DropTrash(paths) => self.do_trash(paths),
            MenuAction::GoTo => self.goto_prompt(),
            MenuAction::Filter => self.filter_prompt(),
            MenuAction::Options => self.modal = Modal::Options { sel: 0 },
            MenuAction::Themes => self.modal = Modal::Themes { sel: self.theme_idx, original: self.theme_idx },
            MenuAction::Help => self.modal = Modal::Help { scroll: 0 },
            MenuAction::Quit => self.should_quit = true,
            MenuAction::Network => match self.sidebar.iter().position(|i| matches!(i, SideItem::Network)) {
                Some(i) => {
                    self.side_state.select(Some(i));
                    self.side_activate(i);
                }
                None => self.set_error("Network is off — turn on SMB in Options (o), then try again"),
            },
            MenuAction::Restore => self.restore(),
            MenuAction::EmptyTrash => {
                self.modal = Modal::Confirm {
                    title: "Empty the trash?".into(),
                    message: "Everything in Trash will be deleted permanently.".into(),
                    yes: "Empty trash".into(),
                    action: ConfirmAction::EmptyTrash,
                    sel: 0,
                }
            }
            MenuAction::SelectAll => self.select_all(),
            MenuAction::ToggleHidden => self.toggle_hidden(),
            MenuAction::Refresh => self.refresh(),
            MenuAction::Unmount(i) => self.unmount(i),
            MenuAction::Eject(i) => self.eject(i),
            MenuAction::OpenPath(p) => {
                self.navigate(p);
                self.focus = Focus::Main;
            }
        }
        None
    }

    /// Open a terminal in `dir`: a new terminal window (like Dolphin) when
    /// `window` and one is available, otherwise a shell inside file_killer.
    fn open_terminal(&mut self, dir: PathBuf, window: bool) -> Option<Action> {
        if window {
            match spawn_terminal_window(&dir) {
                Ok(name) => {
                    self.set_status(format!("Opened {name} in {}", dir.display()));
                    return None;
                }
                Err(e) => self.set_error(format!("{e}; opening a shell inside file_killer instead")),
            }
        }
        Some(Action::Run { program: std::env::var("SHELL").unwrap_or_else(|_| "sh".into()), args: vec![], cwd: dir })
    }

    /// Put paths on the system clipboard with the OSC 52 escape sequence.
    fn copy_location(&mut self, paths: &[PathBuf]) {
        use base64::Engine;
        if paths.is_empty() {
            return;
        }
        let text = paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n");
        let seq = format!("\x1b]52;c;{}\x07", base64::engine::general_purpose::STANDARD.encode(&text));
        self.pending_osc = Some(if std::env::var_os("TMUX").is_some() {
            format!("\x1bPtmux;{}\x1b\\", seq.replace('\x1b', "\x1b\x1b"))
        } else {
            seq
        });
        self.set_status(if paths.len() == 1 {
            format!("Copied {}", text)
        } else {
            format!("Copied {} locations", paths.len())
        });
    }

    fn new_prompt(&mut self, folder: bool) {
        if self.in_trash() {
            return;
        }
        self.modal = if folder {
            Modal::Input { kind: InputKind::NewFolder, title: "New folder".into(), input: Input::new("New Folder") }
        } else {
            Modal::Input { kind: InputKind::NewFile, title: "New file".into(), input: Input::new("New File.txt") }
        };
    }

    fn select_all(&mut self) {
        for &i in &self.view {
            self.marked.insert(self.entries[i].path.clone());
        }
    }

    fn toggle_hidden(&mut self) {
        self.cfg.show_hidden = !self.cfg.show_hidden;
        self.save_cfg();
        self.refresh();
        self.set_status(if self.cfg.show_hidden { "Showing hidden files" } else { "Hiding hidden files" });
    }

    fn resort(&mut self) {
        self.save_cfg();
        self.refresh();
        self.set_status(format!(
            "Sorted by {} ({})",
            self.cfg.sort_key.label(),
            if self.cfg.sort_reverse { "descending" } else { "ascending" }
        ));
    }

    fn files_key(&mut self, k: KeyEvent) -> Option<Action> {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let alt = k.modifiers.contains(KeyModifiers::ALT);
        let shift = k.modifiers.contains(KeyModifiers::SHIFT);
        match k.code {
            KeyCode::Char('a') if ctrl => self.select_all(),
            KeyCode::Char('c') if ctrl => self.copy_to_clipboard(false),
            KeyCode::Char('x') if ctrl => self.copy_to_clipboard(true),
            KeyCode::Char('v') if ctrl => self.paste(),
            KeyCode::Char('d') if ctrl => self.duplicate(),
            KeyCode::Char('b') if ctrl => {
                let p = match self.current() {
                    Some(e) if e.is_dir && !self.marked.is_empty() => e.path.clone(),
                    _ => self.cwd.clone(),
                };
                self.toggle_bookmark(p);
            }
            KeyCode::Char('l') if ctrl => self.goto_prompt(),
            KeyCode::Char('o') if ctrl => return self.activate(),
            KeyCode::Char('f') if ctrl => self.filter_prompt(),
            KeyCode::Char('h') if ctrl => self.toggle_hidden(),
            KeyCode::Char('r') if ctrl => self.refresh(),
            KeyCode::Char('n') if ctrl => self.new_prompt(false),
            KeyCode::Enter if alt => {
                if let Some(e) = self.current() {
                    let p = e.path.clone();
                    self.properties(p);
                }
            }
            KeyCode::Char('1') if ctrl => self.set_view(ViewMode::Icons),
            KeyCode::Char('2') | KeyCode::Char('3') if ctrl => self.set_view(ViewMode::Details),
            KeyCode::Left if self.icons() => self.move_cursor(-1),
            KeyCode::Right if self.icons() => self.move_cursor(1),
            KeyCode::Up | KeyCode::Char('k') => self.move_cursor(-self.row_step()),
            KeyCode::Down | KeyCode::Char('j') => self.move_cursor(self.row_step()),
            KeyCode::PageUp => self.move_cursor(-self.page()),
            KeyCode::PageDown => self.move_cursor(self.page()),
            KeyCode::Home | KeyCode::Char('g') => self.move_cursor(isize::MIN / 2),
            KeyCode::End | KeyCode::Char('G') => self.move_cursor(isize::MAX / 2),
            KeyCode::Enter => return self.activate(),
            KeyCode::Right | KeyCode::Char('l') => return self.open_entry(true),
            KeyCode::Left | KeyCode::Char('h') => self.go_up(),
            KeyCode::Backspace => self.go_back(),
            KeyCode::Char(' ') | KeyCode::Insert => {
                if let Some(e) = self.current() {
                    let p = e.path.clone();
                    if !self.marked.remove(&p) {
                        self.marked.insert(p);
                    }
                    self.move_cursor(1);
                }
            }
            KeyCode::F(4) if shift => return self.open_terminal(self.cwd.clone(), true),
            KeyCode::F(16) => return self.open_terminal(self.cwd.clone(), true),
            KeyCode::F(4) => return self.open_terminal(self.cwd.clone(), false),
            KeyCode::Char('v') => self.set_view(self.cfg.view_mode.toggle()),
            KeyCode::F(5) => self.refresh(),
            KeyCode::F(6) => self.goto_prompt(),
            KeyCode::F(7) | KeyCode::F(10) | KeyCode::Char('N') => self.new_prompt(true),
            KeyCode::Delete if shift => self.delete_permanently(),
            KeyCode::Delete => self.trash(),
            KeyCode::Char('/') => self.filter_prompt(),
            KeyCode::Char('.') => self.toggle_hidden(),
            KeyCode::Char('e') => return self.run_menu(MenuAction::Edit),
            KeyCode::Char('i') => {
                if let Some(e) = self.current() {
                    let p = e.path.clone();
                    self.properties(p);
                }
            }
            KeyCode::Char('m') => {
                let r = self.layout.cursor_rect;
                let (x, y) =
                    if r.width > 0 { (r.x + 2, r.y + 1) } else { (self.layout.main.x + 2, self.layout.main.y + 1) };
                self.context_menu(self.current().is_some(), x, y);
            }
            KeyCode::Char('s') => {
                self.cfg.sort_key = self.cfg.sort_key.next();
                self.resort();
            }
            KeyCode::Char('S') => {
                self.cfg.sort_reverse = !self.cfg.sort_reverse;
                self.resort();
            }
            // r renames; in Trash it restores instead
            KeyCode::Char('r') => {
                if self.in_trash() {
                    self.restore()
                } else {
                    self.rename_prompt()
                }
            }
            KeyCode::Esc => {
                if !self.marked.is_empty() {
                    self.marked.clear();
                } else if !self.filter.is_empty() {
                    let cur = self.current().map(|e| e.path.clone());
                    self.filter.clear();
                    self.apply_filter_keep(cur.as_deref());
                }
            }
            _ => {}
        }
        None
    }

    fn goto_prompt(&mut self) {
        self.modal = Modal::Input {
            kind: InputKind::GoTo,
            title: "Go to location".into(),
            input: Input::new(&format!("{}/", self.cwd.display()).replace("//", "/")),
        };
    }

    fn filter_prompt(&mut self) {
        self.modal =
            Modal::Input { kind: InputKind::Filter, title: "Filter".into(), input: Input::new(&self.filter.clone()) };
    }

    // -----------------------------------------------------------------------
    // key dispatch
    // -----------------------------------------------------------------------

    pub fn on_key(&mut self, k: KeyEvent) -> Option<Action> {
        if k.code == KeyCode::Esc && self.drag.as_ref().is_some_and(|d| d.active) {
            self.drag = None;
            self.set_status("Drag cancelled");
            return None;
        }
        if !matches!(self.modal, Modal::None) {
            return self.modal_key(k);
        }
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let alt = k.modifiers.contains(KeyModifiers::ALT);
        match k.code {
            KeyCode::Char('q') if !alt => {
                self.should_quit = true;
                return None;
            }
            KeyCode::F(9) | KeyCode::Char('o') if !ctrl => {
                self.modal = Modal::Options { sel: 0 };
                return None;
            }
            KeyCode::F(1) | KeyCode::Char('?') => {
                self.modal = Modal::Help { scroll: 0 };
                return None;
            }
            KeyCode::F(2) => {
                self.modal = Modal::Palette { input: Input::default(), sel: 0 };
                return None;
            }
            KeyCode::Char('p') if ctrl => {
                self.modal = Modal::Palette { input: Input::default(), sel: 0 };
                return None;
            }
            KeyCode::Char(c @ '1'..='9') if !ctrl && !alt => {
                self.side_jump(c as usize - '1' as usize);
                return None;
            }
            KeyCode::Tab | KeyCode::BackTab => {
                self.focus = if self.focus == Focus::Main { Focus::Sidebar } else { Focus::Main };
                return None;
            }
            KeyCode::Left if alt => {
                self.go_back();
                return None;
            }
            KeyCode::Right if alt => {
                self.go_forward();
                return None;
            }
            KeyCode::Up if alt => {
                self.go_up();
                return None;
            }
            KeyCode::Home if alt => {
                self.navigate(dirs::home_dir().unwrap_or_else(|| "/".into()));
                return None;
            }
            KeyCode::F(3) => {
                self.cfg.show_preview = !self.cfg.show_preview;
                self.save_cfg();
                return None;
            }
            _ => {}
        }
        match (self.focus, self.main_view) {
            (Focus::Sidebar, _) => {
                self.sidebar_key(k);
                None
            }
            (Focus::Main, MainView::Files) => self.files_key(k),
            (Focus::Main, MainView::Network) => {
                self.net_key(k);
                None
            }
        }
    }

    fn modal_key(&mut self, k: KeyEvent) -> Option<Action> {
        let modal = std::mem::replace(&mut self.modal, Modal::None);
        match modal {
            Modal::None => None,
            Modal::Message { .. } => None,
            Modal::Help { scroll } => {
                let max = HELP.len() as u16;
                self.modal = match k.code {
                    KeyCode::Esc | KeyCode::Char('q') | KeyCode::F(1) | KeyCode::Char('?') | KeyCode::Enter => {
                        Modal::None
                    }
                    KeyCode::Down | KeyCode::Char('j') => Modal::Help { scroll: (scroll + 1).min(max) },
                    KeyCode::Up | KeyCode::Char('k') => Modal::Help { scroll: scroll.saturating_sub(1) },
                    KeyCode::PageDown => Modal::Help { scroll: (scroll + 10).min(max) },
                    KeyCode::PageUp => Modal::Help { scroll: scroll.saturating_sub(10) },
                    _ => Modal::Help { scroll },
                };
                None
            }
            Modal::Confirm { title, message, yes, action, mut sel } => {
                let first = yes.chars().next().map(|c| c.to_ascii_lowercase());
                let go = match k.code {
                    KeyCode::Left
                    | KeyCode::Right
                    | KeyCode::Tab
                    | KeyCode::BackTab
                    | KeyCode::Char('h')
                    | KeyCode::Char('l') => {
                        sel = 1 - sel.min(1);
                        None
                    }
                    KeyCode::Enter => Some(sel == 0),
                    KeyCode::Char('y') | KeyCode::Char('Y') => Some(true),
                    KeyCode::Char(c) if Some(c.to_ascii_lowercase()) == first => Some(true),
                    KeyCode::Char('n')
                    | KeyCode::Char('N')
                    | KeyCode::Char('c')
                    | KeyCode::Esc
                    | KeyCode::Char('q') => Some(false),
                    _ => None,
                };
                match go {
                    Some(true) => match action {
                        ConfirmAction::Delete(t) => {
                            fs_ops::spawn_delete(t, self.job_tx.clone());
                            self.start_job("Deleting");
                            self.marked.clear();
                        }
                        ConfirmAction::Trash(t) => self.do_trash(t),
                        ConfirmAction::EmptyTrash => {
                            fs_ops::spawn_empty_trash(self.job_tx.clone());
                            self.start_job("Emptying trash");
                        }
                    },
                    Some(false) => {}
                    None => self.modal = Modal::Confirm { title, message, yes, action, sel },
                }
                None
            }
            Modal::RunAsk { path, mut sel } => {
                let pick = match k.code {
                    KeyCode::Right | KeyCode::Tab | KeyCode::Char('l') => {
                        sel = (sel + 1) % 3;
                        None
                    }
                    KeyCode::Left | KeyCode::BackTab | KeyCode::Char('h') => {
                        sel = (sel + 2) % 3;
                        None
                    }
                    KeyCode::Enter => Some(sel),
                    KeyCode::Char('r') => Some(0),
                    KeyCode::Char('t') => Some(1),
                    KeyCode::Char('o') => Some(2),
                    KeyCode::Esc | KeyCode::Char('q') => Some(3),
                    _ => None,
                };
                match pick {
                    Some(0) => self.run_detached(&path),
                    Some(1) => return Some(run_in_terminal(&path)),
                    Some(2) => return self.open_file(&path),
                    Some(_) => {}
                    None => self.modal = Modal::RunAsk { path, sel },
                }
                None
            }
            Modal::Palette { mut input, mut sel } => {
                let items = self.palette_items(&input.value);
                match k.code {
                    KeyCode::Esc => return None,
                    KeyCode::Up => sel = sel.saturating_sub(1),
                    KeyCode::Down => sel = (sel + 1).min(items.len().saturating_sub(1)),
                    KeyCode::PageUp => sel = sel.saturating_sub(10),
                    KeyCode::PageDown => sel = (sel + 10).min(items.len().saturating_sub(1)),
                    KeyCode::Enter => {
                        return match items.into_iter().nth(sel) {
                            Some((_, _, a)) => self.run_menu(a),
                            None => None,
                        };
                    }
                    _ => {
                        if input.handle(k) {
                            sel = 0;
                        }
                    }
                }
                self.modal = Modal::Palette { input, sel };
                None
            }
            Modal::Props { path, lines } => {
                match k.code {
                    KeyCode::Char('p') => {
                        let mode = fs::metadata(&path).map(|m| m.permissions().mode() & 0o7777).unwrap_or(0o644);
                        self.modal = Modal::Input {
                            kind: InputKind::Chmod(path),
                            title: "Permissions (octal, e.g. 755)".into(),
                            input: Input::new(&format!("{mode:o}")),
                        };
                    }
                    KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') | KeyCode::Char('i') => {}
                    _ => self.modal = Modal::Props { path, lines },
                }
                None
            }
            Modal::Menu { items, mut sel, x, y } => {
                let n = items.len();
                let step = |from: usize, fwd: bool| {
                    let mut i = from;
                    for _ in 0..n {
                        i = if fwd { (i + 1) % n } else { (i + n - 1) % n };
                        if items[i].1 != MenuAction::Separator {
                            break;
                        }
                    }
                    i
                };
                match k.code {
                    KeyCode::Up | KeyCode::Char('k') => sel = step(sel, false),
                    KeyCode::Down | KeyCode::Char('j') => sel = step(sel, true),
                    KeyCode::Enter | KeyCode::Right if items[sel].1 != MenuAction::Separator => {
                        let a = items[sel].1.clone();
                        return self.run_menu(a);
                    }
                    KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('m') | KeyCode::Left => return None,
                    _ => {}
                }
                self.modal = Modal::Menu { items, sel, x, y };
                None
            }
            Modal::Options { mut sel } => {
                match k.code {
                    KeyCode::Up | KeyCode::Char('k') => sel = sel.checked_sub(1).unwrap_or(OPTION_COUNT - 1),
                    KeyCode::Down | KeyCode::Char('j') => sel = (sel + 1) % OPTION_COUNT,
                    KeyCode::Enter | KeyCode::Char(' ') | KeyCode::Right | KeyCode::Char('l') => {
                        self.modal = Modal::Options { sel };
                        self.option_activate(sel, true);
                        return None;
                    }
                    KeyCode::Left | KeyCode::Char('h') => {
                        self.modal = Modal::Options { sel };
                        self.option_activate(sel, false);
                        return None;
                    }
                    KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('o') | KeyCode::F(9) => return None,
                    _ => {}
                }
                self.modal = Modal::Options { sel };
                None
            }
            Modal::Themes { mut sel, original } => {
                match k.code {
                    KeyCode::Up | KeyCode::Char('k') => sel = sel.checked_sub(1).unwrap_or(THEMES.len() - 1),
                    KeyCode::Down | KeyCode::Char('j') => sel = (sel + 1) % THEMES.len(),
                    KeyCode::Enter => {
                        self.theme_idx = sel;
                        self.theme = Theme::load(self.theme_idx);
                        self.save_cfg();
                        self.set_status(format!("Theme: {} — {}", THEMES[sel].0, THEMES[sel].1));
                        self.modal = Modal::Options { sel: 1 };
                        return None;
                    }
                    KeyCode::Esc | KeyCode::Char('q') => {
                        self.theme_idx = original;
                        self.theme = Theme::load(self.theme_idx);
                        self.modal = Modal::Options { sel: 1 };
                        return None;
                    }
                    _ => {}
                }
                self.theme_idx = sel;
                self.theme = Theme::load(self.theme_idx); // live preview
                self.modal = Modal::Themes { sel, original };
                None
            }
            Modal::Creds(mut form) => {
                let n = form.field_count();
                match k.code {
                    KeyCode::Esc => return None,
                    KeyCode::Tab | KeyCode::Down => form.focus = (form.focus + 1) % n,
                    KeyCode::BackTab | KeyCode::Up => form.focus = (form.focus + n - 1) % n,
                    KeyCode::Enter => {
                        if form.focus + 1 < n && !(form.focus == 2 && !form.need_share()) {
                            form.focus += 1;
                        } else {
                            self.submit_creds(form);
                            return None;
                        }
                    }
                    _ => {
                        form.fields[form.focus].handle(k);
                    }
                }
                self.modal = Modal::Creds(form);
                None
            }
            Modal::Input { kind, title, mut input } => {
                match k.code {
                    KeyCode::Esc => {
                        if let InputKind::Filter = kind {
                            let cur = self.current().map(|e| e.path.clone());
                            self.filter.clear();
                            self.apply_filter_keep(cur.as_deref());
                        }
                        return None;
                    }
                    KeyCode::Enter => return self.submit_input(kind, input.value),
                    KeyCode::Tab => {
                        if let InputKind::GoTo = kind {
                            complete_path(&mut input);
                        }
                    }
                    _ => {
                        input.handle(k);
                        if let InputKind::Filter = kind {
                            self.filter = input.value.clone();
                            self.apply_filter_keep(None);
                            self.table.select(if self.view.is_empty() { None } else { Some(0) });
                        }
                    }
                }
                self.modal = Modal::Input { kind, title, input };
                None
            }
        }
    }

    pub fn option_items(&self) -> Vec<(&'static str, String)> {
        let on = |b: bool| if b { "ON".to_string() } else { "OFF".to_string() };
        vec![
            ("Enable SMB (network shares)", on(self.cfg.smb_enabled)),
            ("Theme", THEMES[self.theme_idx].0.to_string()),
            ("View mode", self.cfg.view_mode.label().to_string()),
            ("Show hidden files", on(self.cfg.show_hidden)),
            ("Preview panel", on(self.cfg.show_preview)),
            (
                "Thumbnails",
                format!(
                    "{}{}",
                    self.cfg.thumb_mode.label(),
                    if self.cfg.thumb_mode == ThumbMode::Auto {
                        if self.imgcat_ok {
                            " → imgcat"
                        } else {
                            " → ASCII"
                        }
                    } else {
                        ""
                    }
                ),
            ),
            ("Folders first", on(self.cfg.dirs_first)),
            ("Sort by", self.cfg.sort_key.label().to_string()),
            ("Reverse sort", on(self.cfg.sort_reverse)),
            ("Confirm before moving to trash", on(self.cfg.confirm_trash)),
            ("Close", String::new()),
        ]
    }

    fn option_activate(&mut self, sel: usize, forward: bool) {
        // item 2 is "View mode"; the rest keep their old numbering below
        let sel = match sel {
            2 => {
                self.set_view(self.cfg.view_mode.toggle());
                return;
            }
            s if s > 2 => s - 1,
            s => s,
        };
        match sel {
            0 => {
                self.cfg.smb_enabled = !self.cfg.smb_enabled;
                if self.cfg.smb_enabled {
                    self.mounts = network::existing_mounts();
                    self.set_status("SMB enabled – \"Network\" added to the sidebar");
                } else {
                    if self.main_view == MainView::Network {
                        self.main_view = MainView::Files;
                    }
                    self.set_status("SMB disabled");
                }
                self.rebuild_sidebar();
            }
            1 => {
                if forward {
                    self.modal = Modal::Themes { sel: self.theme_idx, original: self.theme_idx };
                } else {
                    self.theme_idx = (self.theme_idx + THEMES.len() - 1) % THEMES.len();
                    self.theme = Theme::load(self.theme_idx);
                }
            }
            2 => {
                self.toggle_hidden();
                return;
            }
            3 => self.cfg.show_preview = !self.cfg.show_preview,
            4 => {
                self.cfg.thumb_mode = if forward {
                    self.cfg.thumb_mode.next()
                } else {
                    let mut m = self.cfg.thumb_mode;
                    for _ in 0..3 {
                        m = m.next();
                    }
                    m
                };
                self.thumb = None;
            }
            5 => {
                self.cfg.dirs_first = !self.cfg.dirs_first;
                self.resort();
                return;
            }
            6 => {
                self.cfg.sort_key =
                    if forward { self.cfg.sort_key.next() } else { self.cfg.sort_key.next().next().next() };
                self.resort();
                return;
            }
            7 => {
                self.cfg.sort_reverse = !self.cfg.sort_reverse;
                self.resort();
                return;
            }
            8 => self.cfg.confirm_trash = !self.cfg.confirm_trash,
            _ => {
                self.modal = Modal::None;
                return;
            }
        }
        self.save_cfg();
    }

    fn submit_creds(&mut self, form: CredForm) {
        let creds = Creds {
            user: form.fields[0].value.trim().to_string(),
            domain: form.fields[1].value.trim().to_string(),
            password: form.fields[2].value.clone(),
        };
        match form.target {
            CredTarget::ListShares { host } => {
                self.saved_creds.insert(host.clone(), creds.clone());
                if let Some(h) = self.hosts.iter_mut().find(|h| h.addr == host) {
                    h.share_status = "listing shares…".into();
                }
                self.net_status = format!("Listing shares on {host}…");
                network::spawn_list_shares(host, creds, self.net_tx.clone());
            }
            CredTarget::Mount { host, share } => self.mount(host, share, creds),
            CredTarget::MountAsk { host } => {
                let share = form.fields[3].value.trim().trim_matches('/').to_string();
                if share.is_empty() {
                    self.set_error("A share name is required");
                    return;
                }
                self.mount(host, share, creds);
            }
        }
    }

    fn mount(&mut self, host: String, share: String, creds: Creds) {
        self.saved_creds.insert(host.clone(), creds.clone());
        self.net_status = format!("Mounting //{host}/{share}…");
        self.set_status(format!("Mounting //{host}/{share}…"));
        network::spawn_mount(host, share, creds, self.net_tx.clone());
    }

    fn submit_input(&mut self, kind: InputKind, value: String) -> Option<Action> {
        let name = value.trim().to_string();
        let bad_name = |n: &str| n.is_empty() || n.contains('/') || n == "." || n == "..";
        match kind {
            InputKind::Filter => {
                self.filter = value;
                self.apply_filter_keep(None);
            }
            InputKind::Rename(old) => {
                if bad_name(&name) {
                    self.set_error("Invalid name");
                    return None;
                }
                let dest = old.with_file_name(&name);
                if dest == old {
                    return None;
                }
                if fs_ops::exists_nofollow(&dest) {
                    self.set_error(format!("'{name}' already exists"));
                    return None;
                }
                match fs::rename(&old, &dest) {
                    Ok(()) => {
                        self.refresh();
                        self.select_path(&dest);
                        self.set_status(format!("Renamed to {name}"));
                    }
                    Err(e) => self.set_error(format!("Rename failed: {e}")),
                }
            }
            InputKind::NewFolder | InputKind::NewFile => {
                if bad_name(&name) {
                    self.set_error("Invalid name");
                    return None;
                }
                let dest = self.cwd.join(&name);
                let res = if matches!(kind, InputKind::NewFolder) {
                    fs::create_dir(&dest)
                } else {
                    fs::OpenOptions::new().write(true).create_new(true).open(&dest).map(|_| ())
                };
                match res {
                    Ok(()) => {
                        self.refresh();
                        self.select_path(&dest);
                        self.set_status(format!("Created {name}"));
                    }
                    Err(e) => self.set_error(format!("{name}: {e}")),
                }
            }
            InputKind::GoTo => {
                let p = expand_tilde(&name);
                let p = if p.is_absolute() { p } else { self.cwd.join(p) };
                if p.is_dir() {
                    self.navigate(p);
                } else if p.exists() {
                    let parent = p.parent().unwrap_or(Path::new("/")).to_path_buf();
                    self.navigate_select(parent, Some(normalize(&p)));
                } else {
                    self.set_error(format!("{} does not exist", p.display()));
                }
            }
            InputKind::Connect => match network::parse_smb_address(&name) {
                Some((host, share)) => {
                    let target = match share {
                        Some(s) => CredTarget::Mount { host: host.clone(), share: s },
                        None if fs_ops::which("smbclient") => CredTarget::ListShares { host: host.clone() },
                        None => CredTarget::MountAsk { host: host.clone() },
                    };
                    if !self.hosts.iter().any(|h| h.addr == host) {
                        self.hosts.push(SmbHost {
                            addr: host.clone(),
                            name: None,
                            shares: vec![],
                            share_status: String::new(),
                        });
                    }
                    self.modal = Modal::Creds(self.cred_form(target, &host));
                }
                None => self.set_error("Invalid address"),
            },
            InputKind::Chmod(p) => match u32::from_str_radix(&name, 8) {
                Ok(mode) if mode <= 0o7777 => match fs::set_permissions(&p, fs::Permissions::from_mode(mode)) {
                    Ok(()) => {
                        self.refresh();
                        self.set_status(format!("Permissions set to {mode:o}"));
                    }
                    Err(e) => self.set_error(format!("chmod failed: {e}")),
                },
                _ => self.set_error("Invalid octal mode"),
            },
            InputKind::Symlink(target) => {
                if bad_name(&name) {
                    self.set_error("Invalid name");
                    return None;
                }
                let dest = self.cwd.join(&name);
                match std::os::unix::fs::symlink(&target, &dest) {
                    Ok(()) => {
                        self.refresh();
                        self.select_path(&dest);
                    }
                    Err(e) => self.set_error(format!("symlink failed: {e}")),
                }
            }
            InputKind::OpenWith(paths) => {
                let mut parts = name.split_whitespace().map(String::from);
                let program = parts.next()?;
                let mut args: Vec<String> = parts.collect();
                args.extend(paths.iter().map(|p| p.to_string_lossy().into_owned()));
                return Some(Action::Run { program, args, cwd: self.cwd.clone() });
            }
        }
        None
    }

    // -----------------------------------------------------------------------
    // mouse
    // -----------------------------------------------------------------------

    /// The file-panel item at a screen position (index into `view`).
    fn item_at(&self, x: u16, y: u16) -> Option<usize> {
        let r = self.layout.main;
        let inside = |r: Rect| x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height;
        if self.main_view != MainView::Files || !inside(r) {
            return None;
        }
        if self.icons() {
            return self.layout.tiles.iter().find(|(t, _)| inside(*t)).map(|(_, i)| *i);
        }
        if y == r.y {
            return None; // the column headings
        }
        let idx = (y - r.y - 1) as usize + self.table.offset();
        (idx < self.view.len()).then_some(idx)
    }

    /// The folder that dragged items would go into if released at (x, y):
    /// a folder in the file panel, a sidebar place, or part of the path in
    /// the top bar. Never one of the dragged items, a folder inside them, or
    /// the folder they are already in.
    pub fn drop_target_at(&self, x: u16, y: u16) -> Option<PathBuf> {
        let drag = self.drag.as_ref()?;
        let inside = |r: Rect| x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height;
        let dest = if let Some(i) = self.item_at(x, y) {
            let e = &self.entries[self.view[i]];
            e.is_dir.then(|| e.path.clone())
        } else if inside(self.layout.sidebar) {
            let idx = (y - self.layout.sidebar.y) as usize + self.side_state.offset();
            self.sidebar.get(idx).and_then(|it| self.side_item_path(it))
        } else {
            self.layout.crumbs.iter().find(|(r, _)| inside(*r)).map(|(_, p)| p.clone())
        }?;
        if drag.paths.iter().any(|p| dest.starts_with(p) || p.parent() == Some(dest.as_path())) {
            return None;
        }
        Some(dest)
    }

    /// The menu shown when dragged items are released over a folder.
    fn drop_menu(&mut self, paths: Vec<PathBuf>, dest: PathBuf, x: u16, y: u16) {
        let items = if dest == fs_ops::trash_files_dir() {
            vec![
                ("Move to trash".to_string(), MenuAction::DropTrash(paths)),
                (String::new(), MenuAction::Separator),
                ("Cancel".to_string(), MenuAction::Cancel),
            ]
        } else {
            vec![
                ("Move here".to_string(), MenuAction::DropMove { paths: paths.clone(), dest: dest.clone() }),
                ("Copy here".to_string(), MenuAction::DropCopy { paths: paths.clone(), dest: dest.clone() }),
                ("Link here".to_string(), MenuAction::DropLink { paths, dest }),
                (String::new(), MenuAction::Separator),
                ("Cancel".to_string(), MenuAction::Cancel),
            ]
        };
        self.open_menu(items, x, y);
    }

    pub fn on_mouse(&mut self, m: MouseEvent) -> Option<Action> {
        let (x, y) = (m.column, m.row);
        let inside = |r: Rect| x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height;
        let key = |c: KeyCode| KeyEvent::new(c, KeyModifiers::NONE);
        match m.kind {
            MouseEventKind::ScrollDown | MouseEventKind::ScrollUp => {
                let down = matches!(m.kind, MouseEventKind::ScrollDown);
                if !matches!(self.modal, Modal::None) {
                    return self.modal_key(key(if down { KeyCode::Down } else { KeyCode::Up }));
                }
                if inside(self.layout.sidebar) {
                    self.side_move(if down { 1 } else { -1 });
                } else if inside(self.layout.main) {
                    match self.main_view {
                        MainView::Files => {
                            let n = if self.icons() { self.row_step() } else { 3 };
                            self.move_cursor(if down { n } else { -n })
                        }
                        MainView::Network => self.net_key(key(if down { KeyCode::Down } else { KeyCode::Up })),
                    }
                }
                None
            }
            MouseEventKind::Down(btn) => {
                let dbl = matches!(self.last_click, Some((t, lx, ly)) if t.elapsed() < Duration::from_millis(400) && ly == y && lx.abs_diff(x) < 3);
                self.last_click = Some((Instant::now(), x, y));
                if !matches!(self.modal, Modal::None) {
                    return self.modal_click(x, y, dbl, inside(self.layout.modal));
                }
                let right = btn == MouseButton::Right;
                if btn == MouseButton::Left && inside(self.layout.options_btn) {
                    self.modal = Modal::Options { sel: 0 };
                    return None;
                }
                if inside(self.layout.icons_btn) {
                    self.set_view(ViewMode::Icons);
                    return None;
                }
                if inside(self.layout.details_btn) {
                    self.set_view(ViewMode::Details);
                    return None;
                }
                if inside(self.layout.back_btn) {
                    self.go_back();
                    return None;
                }
                if inside(self.layout.fwd_btn) {
                    self.go_forward();
                    return None;
                }
                if inside(self.layout.up_btn) {
                    self.go_up();
                    return None;
                }
                if let Some((_, p)) = self.layout.crumbs.iter().find(|(r, _)| inside(*r)).cloned() {
                    self.navigate(p);
                    return None;
                }
                if inside(self.layout.sidebar) {
                    let mut idx = (y - self.layout.sidebar.y) as usize + self.side_state.offset();
                    // a drive's space line belongs to the drive above it
                    if matches!(self.sidebar.get(idx), Some(SideItem::DriveSpace(_))) {
                        idx -= 1;
                    }
                    if let Some(item) = self.sidebar.get(idx).cloned() {
                        if matches!(item, SideItem::Header(_)) {
                            return None;
                        }
                        // the eject button at the right end of a drive's row
                        let eject_x = self.layout.sidebar.x + self.layout.sidebar.width.saturating_sub(3);
                        if let (SideItem::Drive(i), false) = (&item, right) {
                            if x >= eject_x && drives::can_eject() {
                                self.side_state.select(Some(idx));
                                self.eject(*i);
                                return None;
                            }
                        }
                        self.side_state.select(Some(idx));
                        if right {
                            let mut items = Vec::new();
                            if let Some(p) = self.side_item_path(&item) {
                                items.push(("Open".to_string(), MenuAction::OpenPath(p.clone())));
                                if terminal_window_available() {
                                    items.push((
                                        "Open terminal here".into(),
                                        MenuAction::Terminal { dir: p.clone(), window: true },
                                    ));
                                }
                                items.push((
                                    if terminal_window_available() {
                                        "Open terminal here (in file_killer)"
                                    } else {
                                        "Open terminal here"
                                    }
                                    .into(),
                                    MenuAction::Terminal { dir: p.clone(), window: false },
                                ));
                                items.push(("Copy location".into(), MenuAction::CopyPath(vec![p.clone()])));
                                items.push(("Properties".to_string(), MenuAction::Properties(p)));
                            }
                            match item {
                                SideItem::Mount(i) => items.push(("Unmount".into(), MenuAction::Unmount(i))),
                                SideItem::Drive(i) if drives::can_eject() => {
                                    items.push(("Eject".into(), MenuAction::Eject(i)))
                                }
                                SideItem::Place { path, bookmark: true, .. } => {
                                    items.push(("Remove from Places".into(), MenuAction::Bookmark(path)))
                                }
                                SideItem::Trash => items.push(("Empty trash".into(), MenuAction::EmptyTrash)),
                                _ => {}
                            }
                            self.open_menu(items, x, y);
                        } else {
                            self.side_activate(idx);
                        }
                    }
                    return None;
                }
                if inside(self.layout.main) {
                    self.focus = Focus::Main;
                    match self.main_view {
                        MainView::Files => {
                            if !self.icons() && y == self.layout.main.y {
                                // header click: sort by that column
                                if !right {
                                    use crate::ui::{DATE_MIN_TABLE_W, DATE_W, SIZE_W};
                                    let w = self.layout.main.width;
                                    let rel = x - self.layout.main.x;
                                    let date = if w >= DATE_MIN_TABLE_W { DATE_W + 1 } else { 0 };
                                    let key = if date > 0 && rel >= w - DATE_W {
                                        SortKey::Modified
                                    } else if rel >= w.saturating_sub(date + SIZE_W) {
                                        SortKey::Size
                                    } else {
                                        SortKey::Name
                                    };
                                    if self.cfg.sort_key == key {
                                        self.cfg.sort_reverse = !self.cfg.sort_reverse;
                                    } else {
                                        self.cfg.sort_key = key;
                                        self.cfg.sort_reverse = false;
                                    }
                                    self.resort();
                                }
                                return None;
                            }
                            let hit = if self.icons() {
                                self.layout.tiles.iter().find(|(r, _)| inside(*r)).map(|(_, i)| *i)
                            } else {
                                let idx = (y - self.layout.main.y - 1) as usize + self.table.offset();
                                (idx < self.view.len()).then_some(idx)
                            };
                            if let Some(idx) = hit {
                                let p = self.entries[self.view[idx]].path.clone();
                                let item = p.clone();
                                if right {
                                    // right-clicking outside the marked set acts on that item alone
                                    if !self.marked.is_empty() && !self.marked.contains(&p) {
                                        self.marked.clear();
                                    }
                                } else if m.modifiers.contains(KeyModifiers::CONTROL) {
                                    if !self.marked.remove(&p) {
                                        self.marked.insert(p);
                                    }
                                } else if m.modifiers.contains(KeyModifiers::SHIFT) {
                                    let from = self.table.selected().unwrap_or(idx);
                                    for i in from.min(idx)..=from.max(idx) {
                                        self.marked.insert(self.entries[self.view[i]].path.clone());
                                    }
                                }
                                self.table.select(Some(idx));
                                let plain =
                                    !right && !m.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::SHIFT);
                                if plain {
                                    // dragging a marked item takes all marked items along
                                    let paths = if self.marked.contains(&item) { self.targets() } else { vec![item] };
                                    self.drag = Some(DragState {
                                        paths,
                                        start: (x, y),
                                        pos: (x, y),
                                        active: false,
                                        target: None,
                                    });
                                }
                            }
                            if right {
                                self.context_menu(hit.is_some(), x, y);
                            } else if dbl && hit.is_some() {
                                self.last_click = None;
                                return self.activate();
                            }
                        }
                        MainView::Network => {
                            let idx = (y - self.layout.main.y) as usize + self.net_state.offset();
                            if idx < self.net_rows().len() {
                                self.net_state.select(Some(idx));
                                if dbl || right {
                                    if right {
                                        if let Some(NetRow::Mounted(i)) = self.net_rows().get(idx).cloned() {
                                            let path = self.mounts[i].path.clone();
                                            let mut items = vec![("Open".into(), MenuAction::OpenPath(path.clone()))];
                                            if terminal_window_available() {
                                                items.push((
                                                    "Open terminal here".into(),
                                                    MenuAction::Terminal { dir: path.clone(), window: true },
                                                ));
                                            }
                                            items.push((
                                                "Open terminal here (in file_killer)".into(),
                                                MenuAction::Terminal { dir: path, window: false },
                                            ));
                                            items.push(("Unmount".into(), MenuAction::Unmount(i)));
                                            self.open_menu(items, x, y);
                                        }
                                    } else {
                                        self.last_click = None;
                                        self.net_activate(idx);
                                    }
                                }
                            }
                        }
                    }
                }
                None
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                if let Some(d) = self.drag.as_mut() {
                    // a small wobble while clicking isn't a drag
                    if !d.active && (x.abs_diff(d.start.0) >= 2 || y != d.start.1) {
                        d.active = true;
                    }
                    d.pos = (x, y);
                }
                if self.drag.as_ref().is_some_and(|d| d.active) {
                    let target = self.drop_target_at(x, y);
                    if let Some(d) = self.drag.as_mut() {
                        d.target = target;
                    }
                }
                None
            }
            MouseEventKind::Up(MouseButton::Left) => {
                if let Some(d) = self.drag.take() {
                    if d.active {
                        self.last_click = None; // a drag isn't half of a double-click
                        match d.target {
                            Some(dest) => self.drop_menu(d.paths, dest, x, y),
                            None => self.set_status("Nothing dropped · release over a folder to move or copy there"),
                        }
                    }
                }
                None
            }
            _ => None,
        }
    }

    fn modal_click(&mut self, x: u16, y: u16, dbl: bool, in_modal: bool) -> Option<Action> {
        let hit = self
            .layout
            .modal_items
            .iter()
            .find(|(r, _)| x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height)
            .map(|(_, i)| *i);
        let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        match (&mut self.modal, hit) {
            (Modal::Menu { sel, items, .. }, Some(i)) => {
                if items[i].1 != MenuAction::Separator {
                    *sel = i;
                    return self.modal_key(enter);
                }
            }
            (Modal::Options { sel }, Some(i)) => {
                *sel = i;
                return self.modal_key(enter);
            }
            (Modal::Palette { sel, .. }, Some(i)) => {
                *sel = i;
                return self.modal_key(enter);
            }
            (Modal::Themes { sel, .. }, Some(i)) => {
                *sel = i;
                self.theme_idx = i;
                self.theme = Theme::load(self.theme_idx);
                if dbl {
                    return self.modal_key(enter);
                }
            }
            (Modal::Creds(form), Some(i)) => form.focus = i,
            (Modal::RunAsk { sel, .. }, Some(i)) => {
                if i < 3 {
                    *sel = i;
                    return self.modal_key(enter);
                }
                self.modal = Modal::None;
            }
            (Modal::Confirm { .. }, Some(i)) => {
                let k = if i == 0 { KeyCode::Char('y') } else { KeyCode::Char('n') };
                return self.modal_key(KeyEvent::new(k, KeyModifiers::NONE));
            }
            (Modal::Message { .. }, _) => self.modal = Modal::None,
            (
                Modal::Menu { .. }
                | Modal::Options { .. }
                | Modal::Help { .. }
                | Modal::Props { .. }
                | Modal::Palette { .. },
                None,
            ) if !in_modal => {
                self.modal = Modal::None;
            }
            (Modal::Themes { original, .. }, None) if !in_modal => {
                self.theme_idx = *original;
                self.theme = Theme::load(self.theme_idx);
                self.modal = Modal::Options { sel: 1 };
            }
            _ => {}
        }
        None
    }
}

/// Ask to be told (via a flag) when SIGUSR1 arrives: Settings sends it when
/// the desktop palette changes (A4).
fn register_reload() -> Arc<AtomicBool> {
    let flag = Arc::new(AtomicBool::new(false));
    let _ = signal_hook::flag::register(signal_hook::consts::SIGUSR1, flag.clone());
    flag
}

/// Terminal emulators tried for "Open terminal here", with the arguments that
/// set their working directory ("{}" is replaced by the folder).
const TERMINALS: &[(&str, &[&str])] = &[
    ("konsole", &["--workdir", "{}"]),
    ("gnome-terminal", &["--working-directory={}"]),
    ("kgx", &["--working-directory={}"]),
    ("ptyxis", &["-d", "{}"]),
    ("xfce4-terminal", &["--working-directory={}"]),
    ("mate-terminal", &["--working-directory={}"]),
    ("lxterminal", &["--working-directory={}"]),
    ("tilix", &["-w", "{}"]),
    ("terminator", &["--working-directory={}"]),
    ("ghostty", &["--working-directory={}"]),
    ("wezterm", &["start", "--cwd", "{}"]),
    ("kitty", &["--directory", "{}"]),
    ("alacritty", &["--working-directory", "{}"]),
    ("foot", &["-D", "{}"]),
    ("x-terminal-emulator", &[]),
    ("urxvt", &["-cd", "{}"]),
    ("xterm", &[]),
];

/// Can "Open terminal here" start a separate terminal window?
fn terminal_window_available() -> bool {
    if cfg!(target_os = "macos") {
        return true;
    }
    has_gui()
        && (std::env::var("TERMINAL").map(|t| fs_ops::which(&t)).unwrap_or(false)
            || TERMINALS.iter().any(|(bin, _)| fs_ops::which(bin)))
}

/// Start a terminal window in `dir`, detached from file_killer. Returns its name.
fn spawn_terminal_window(dir: &Path) -> Result<String, String> {
    if !has_gui() {
        return Err("No graphical session".into());
    }
    let d = dir.to_string_lossy().into_owned();
    let (prog, args): (String, Vec<String>) = if cfg!(target_os = "macos") {
        ("open".into(), vec!["-a".into(), "Terminal".into(), d.clone()])
    } else if let Some(t) = std::env::var("TERMINAL").ok().filter(|t| fs_ops::which(t)) {
        (t, vec![])
    } else {
        let (bin, a) =
            TERMINALS.iter().find(|(bin, _)| fs_ops::which(bin)).ok_or("No terminal emulator found (set $TERMINAL)")?;
        (bin.to_string(), a.iter().map(|x| x.replace("{}", &d)).collect())
    };
    Command::new(&prog)
        .args(&args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(|e| format!("{prog}: {e}"))?;
    Ok(prog)
}

/// Run an executable in file_killer's own terminal; afterwards say how it
/// ended and wait for Enter, so its output can be read.
fn run_in_terminal(p: &Path) -> Action {
    let dir = p.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
    Action::Run {
        program: "sh".into(),
        args: vec![
            "-c".into(),
            r#""$0"; s=$?; printf '\n[%s exited with %s] Press Enter to go back to file_killer ' "${0##*/}" "$s"; read _"#
                .into(),
            p.to_string_lossy().into_owned(),
        ],
        cwd: dir,
    }
}

fn describe(t: &[PathBuf]) -> String {
    if t.len() == 1 {
        format!("'{}'", t[0].file_name().unwrap_or_default().to_string_lossy())
    } else {
        format!("{} items", t.len())
    }
}

/// Tab completion for the "Go to" prompt.
fn complete_path(input: &mut Input) {
    let v = input.value.clone();
    let p = expand_tilde(&v);
    let (dir, prefix) = if v.ends_with('/') {
        (p.clone(), String::new())
    } else {
        (
            p.parent().map(Path::to_path_buf).unwrap_or_else(|| "/".into()),
            p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        )
    };
    let Ok(rd) = fs::read_dir(&dir) else { return };
    let mut matches: Vec<String> = rd
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(&prefix) && (prefix.starts_with('.') || !n.starts_with('.')))
        .collect();
    matches.sort();
    let Some(first) = matches.first().cloned() else { return };
    // longest common prefix
    let mut common = first.clone();
    for m in &matches[1..] {
        while !m.starts_with(&common) {
            common.pop();
        }
    }
    let mut out = dir.join(&common).display().to_string();
    if matches.len() == 1 {
        out.push('/');
    }
    *input = Input::new(&out);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn norm() {
        assert_eq!(normalize(Path::new("/a/b/../c/./d")), PathBuf::from("/a/c/d"));
        assert_eq!(normalize(Path::new("/..")), PathBuf::from("/"));
    }
    #[test]
    fn archives() {
        assert_eq!(archive_stem("x.tar.gz"), Some(("x".into(), ".tar.gz")));
        assert_eq!(archive_stem("Photos.ZIP"), Some(("Photos".into(), ".zip")));
        assert_eq!(archive_stem("a.txt"), None);
    }
    #[test]
    fn input_editing() {
        let mut i = Input::new("héllo");
        i.handle(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE));
        i.handle(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
        assert_eq!(i.value, "hélo");
        i.handle(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
        assert_eq!(i.value, "hélxo");
    }
}
