//! File-system helpers: directory listing, sorting, copy / move / delete jobs
//! (run on background threads) and a freedesktop.org compatible trash.

use crate::config::SortKey;
use std::cmp::Ordering;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::{Instant, SystemTime};

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub broken_link: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub mode: u32,
}

impl Entry {
    pub fn is_exec(&self) -> bool {
        !self.is_dir && self.mode & 0o111 != 0
    }
    pub fn extension(&self) -> String {
        if self.is_dir {
            return String::new();
        }
        Path::new(&self.name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
    }
}

pub fn read_dir(dir: &Path, show_hidden: bool) -> io::Result<Vec<Entry>> {
    let mut out = Vec::new();
    for de in fs::read_dir(dir)? {
        let Ok(de) = de else { continue };
        let name = de.file_name().to_string_lossy().into_owned();
        if !show_hidden && name.starts_with('.') {
            continue;
        }
        let path = de.path();
        let Ok(lmeta) = fs::symlink_metadata(&path) else { continue };
        let is_symlink = lmeta.file_type().is_symlink();
        let (meta, broken) = if is_symlink {
            match fs::metadata(&path) {
                Ok(m) => (m, false),
                Err(_) => (lmeta, true),
            }
        } else {
            (lmeta, false)
        };
        out.push(Entry {
            name,
            path,
            is_dir: meta.is_dir(),
            is_symlink,
            broken_link: broken,
            size: meta.len(),
            modified: meta.modified().ok(),
            mode: meta.permissions().mode(),
        });
    }
    Ok(out)
}

/// Case-insensitive "natural" comparison (file2 < file10).
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let a = a.to_lowercase();
    let b = b.to_lowercase();
    let (mut ai, mut bi) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let mut na = String::new();
                while let Some(c) = ai.peek().copied().filter(|c| c.is_ascii_digit()) {
                    na.push(c);
                    ai.next();
                }
                let mut nb = String::new();
                while let Some(c) = bi.peek().copied().filter(|c| c.is_ascii_digit()) {
                    nb.push(c);
                    bi.next();
                }
                let ta = na.trim_start_matches('0');
                let tb = nb.trim_start_matches('0');
                let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(x), Some(y)) => {
                if x != y {
                    return x.cmp(&y);
                }
                ai.next();
                bi.next();
            }
        }
    }
}

pub fn sort_entries(v: &mut [Entry], key: SortKey, reverse: bool, dirs_first: bool) {
    v.sort_by(|a, b| {
        if dirs_first && a.is_dir != b.is_dir {
            return b.is_dir.cmp(&a.is_dir);
        }
        let ord = match key {
            SortKey::Name => natural_cmp(&a.name, &b.name),
            SortKey::Size => a.size.cmp(&b.size).then_with(|| natural_cmp(&a.name, &b.name)),
            SortKey::Modified => a.modified.cmp(&b.modified).then_with(|| natural_cmp(&a.name, &b.name)),
            SortKey::Type => a.extension().cmp(&b.extension()).then_with(|| natural_cmp(&a.name, &b.name)),
        };
        if reverse {
            ord.reverse()
        } else {
            ord
        }
    });
}

pub fn human_size(n: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    if n < 1024 {
        return format!("{n} B");
    }
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if v < 10.0 {
        format!("{v:.1} {}", UNITS[i])
    } else {
        format!("{v:.0} {}", UNITS[i])
    }
}

pub fn format_time(t: Option<SystemTime>) -> String {
    match t {
        Some(t) => chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%d %H:%M").to_string(),
        None => "-".into(),
    }
}

pub fn format_mode(mode: u32, is_dir: bool, is_link: bool) -> String {
    let mut s = String::with_capacity(10);
    s.push(if is_link {
        'l'
    } else if is_dir {
        'd'
    } else {
        '-'
    });
    for shift in [6, 3, 0] {
        let bits = (mode >> shift) & 7;
        s.push(if bits & 4 != 0 { 'r' } else { '-' });
        s.push(if bits & 2 != 0 { 'w' } else { '-' });
        s.push(if bits & 1 != 0 { 'x' } else { '-' });
    }
    s
}

pub fn exists_nofollow(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok()
}

/// Returns a path in `dir` named `name`, or `name (1)`, `name (2)` … if taken.
pub fn unique_dest(dir: &Path, name: &OsStr) -> PathBuf {
    let first = dir.join(name);
    if !exists_nofollow(&first) {
        return first;
    }
    let name_s = name.to_string_lossy();
    let p = Path::new(name);
    let (stem, ext) = match (p.file_stem(), p.extension()) {
        (Some(s), Some(e)) if !name_s.starts_with('.') || name_s.matches('.').count() > 1 => {
            let s = s.to_string_lossy().into_owned();
            // keep ".tar.gz" together
            if s.ends_with(".tar") {
                (s.trim_end_matches(".tar").to_string(), format!(".tar.{}", e.to_string_lossy()))
            } else {
                (s, format!(".{}", e.to_string_lossy()))
            }
        }
        _ => (name_s.into_owned(), String::new()),
    };
    for i in 1.. {
        let cand = dir.join(format!("{stem} ({i}){ext}"));
        if !exists_nofollow(&cand) {
            return cand;
        }
    }
    unreachable!()
}

pub fn remove_path(p: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(p)?;
    if meta.is_dir() {
        fs::remove_dir_all(p)
    } else {
        fs::remove_file(p)
    }
}

/// Recursive size / file count / dir count. Stops counting after `cap` entries.
pub fn dir_stats(p: &Path, cap: usize) -> (u64, usize, usize, bool) {
    let mut size = 0;
    let (mut files, mut dirs) = (0, 0);
    let mut stack = vec![p.to_path_buf()];
    let mut seen = 0usize;
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            seen += 1;
            if seen > cap {
                return (size, files, dirs, true);
            }
            let Ok(m) = fs::symlink_metadata(e.path()) else { continue };
            if m.is_dir() {
                dirs += 1;
                stack.push(e.path());
            } else {
                files += 1;
                size += m.len();
            }
        }
    }
    (size, files, dirs, false)
}

fn total_size(p: &Path) -> u64 {
    match fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => dir_stats(p, usize::MAX).0,
        Ok(m) => m.len(),
        Err(_) => 0,
    }
}

/// Free / total bytes of the file system containing `p`.
pub fn disk_space(p: &Path) -> Option<(u64, u64)> {
    let c = std::ffi::CString::new(p.as_os_str().as_bytes()).ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: c is a valid NUL terminated string and st a valid out pointer.
    let r = unsafe { libc::statvfs(c.as_ptr(), &mut st) };
    if r != 0 {
        return None;
    }
    let bs = st.f_frsize as u64;
    Some((st.f_bavail as u64 * bs, st.f_blocks as u64 * bs))
}

/// A file that looks like a program but isn't executable yet: a script
/// (`#!`), a Linux program (ELF) or an AppImage.
pub fn runnable(e: &Entry) -> bool {
    if e.is_dir || e.is_exec() || e.broken_link {
        return false;
    }
    if e.extension() == "appimage" {
        return true;
    }
    let mut head = [0u8; 4];
    let n = fs::File::open(&e.path).and_then(|mut f| std::io::Read::read(&mut f, &mut head)).unwrap_or(0);
    head[..n].starts_with(b"#!") || head[..n] == *b"\x7fELF"
}

/// `mode` with execute added wherever it can be read (chmod +x, minus the
/// people who can't read it anyway).
pub fn with_exec(mode: u32) -> u32 {
    mode | ((mode & 0o444) >> 2)
}

pub fn which(cmd: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| {
            std::env::split_paths(&paths).any(|d| {
                let p = d.join(cmd);
                fs::metadata(&p).map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false)
            })
        })
        .unwrap_or(false)
}

pub fn user_name(uid: u32) -> String {
    lookup_name("/etc/passwd", uid).unwrap_or_else(|| uid.to_string())
}
pub fn group_name(gid: u32) -> String {
    lookup_name("/etc/group", gid).unwrap_or_else(|| gid.to_string())
}
fn lookup_name(file: &str, id: u32) -> Option<String> {
    let s = fs::read_to_string(file).ok()?;
    s.lines().find_map(|l| {
        let mut it = l.split(':');
        let name = it.next()?;
        it.next();
        let n: u32 = it.next()?.parse().ok()?;
        (n == id).then(|| name.to_string())
    })
}

pub fn current_uid() -> u32 {
    // SAFETY: getuid never fails.
    unsafe { libc::getuid() }
}
pub fn current_gid() -> u32 {
    // SAFETY: getgid never fails.
    unsafe { libc::getgid() }
}

/// Owner (uid, gid) of a path.
pub fn owner(p: &Path) -> Option<(u32, u32)> {
    fs::symlink_metadata(p).ok().map(|m| (m.uid(), m.gid()))
}

// ---------------------------------------------------------------------------
// Background jobs
// ---------------------------------------------------------------------------

pub enum JobMsg {
    Progress { label: String, done: u64, total: u64, current: String },
    Finished { label: String, errors: Vec<String>, select: Option<PathBuf> },
}

struct Progress {
    tx: Sender<JobMsg>,
    label: String,
    done: u64,
    total: u64,
    last: Instant,
}

impl Progress {
    fn new(tx: Sender<JobMsg>, label: &str, total: u64) -> Self {
        Progress { tx, label: label.to_string(), done: 0, total, last: Instant::now() }
    }
    fn add(&mut self, n: u64, current: &Path) {
        self.done += n;
        if self.last.elapsed().as_millis() > 80 {
            self.last = Instant::now();
            let _ = self.tx.send(JobMsg::Progress {
                label: self.label.clone(),
                done: self.done,
                total: self.total.max(1),
                current: current.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            });
        }
    }
    fn finish(self, errors: Vec<String>, select: Option<PathBuf>) {
        let _ = self.tx.send(JobMsg::Finished { label: self.label, errors, select });
    }
}

fn copy_file(src: &Path, dst: &Path, p: &mut Progress) -> io::Result<()> {
    let mut input = fs::File::open(src)?;
    let mut output = fs::OpenOptions::new().write(true).create_new(true).open(dst)?;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        output.write_all(&buf[..n])?;
        p.add(n as u64, src);
    }
    let perm = fs::metadata(src)?.permissions();
    fs::set_permissions(dst, perm)?;
    Ok(())
}

fn copy_recursive(src: &Path, dst: &Path, p: &mut Progress, errors: &mut Vec<String>) {
    let meta = match fs::symlink_metadata(src) {
        Ok(m) => m,
        Err(e) => {
            errors.push(format!("{}: {e}", src.display()));
            return;
        }
    };
    let ft = meta.file_type();
    let res = if ft.is_symlink() {
        fs::read_link(src).and_then(|t| std::os::unix::fs::symlink(t, dst))
    } else if ft.is_dir() {
        match fs::create_dir(dst) {
            Ok(()) => {
                match fs::read_dir(src) {
                    Ok(rd) => {
                        for e in rd.flatten() {
                            copy_recursive(&e.path(), &dst.join(e.file_name()), p, errors);
                        }
                    }
                    Err(e) => errors.push(format!("{}: {e}", src.display())),
                }
                fs::set_permissions(dst, meta.permissions())
            }
            Err(e) => Err(e),
        }
    } else {
        copy_file(src, dst, p)
    };
    if let Err(e) = res {
        errors.push(format!("{}: {e}", src.display()));
    }
}

fn file_name_of(p: &Path) -> OsString {
    p.file_name().map(|n| n.to_os_string()).unwrap_or_else(|| OsString::from("unnamed"))
}

/// Copy (or move when `mv`) `sources` into `dest_dir` on a background thread.
pub fn spawn_transfer(sources: Vec<PathBuf>, dest_dir: PathBuf, mv: bool, tx: Sender<JobMsg>) {
    thread::spawn(move || {
        let label = if mv { "Moving" } else { "Copying" };
        let mut errors = Vec::new();
        let mut last_dest = None;
        // Moves within one file system are instant renames; only count bytes for copies.
        let total: u64 = if mv { 0 } else { sources.iter().map(|s| total_size(s)).sum() };
        let mut p = Progress::new(tx, label, total);
        for src in &sources {
            if dest_dir.starts_with(src) {
                errors.push(format!("cannot {} '{}' into itself", if mv { "move" } else { "copy" }, src.display()));
                continue;
            }
            if mv && src.parent() == Some(dest_dir.as_path()) {
                continue; // moving onto itself: nothing to do
            }
            let dest = unique_dest(&dest_dir, &file_name_of(src));
            if mv {
                match fs::rename(src, &dest) {
                    Ok(()) => {}
                    Err(e) if e.raw_os_error() == Some(libc::EXDEV) => {
                        p.total += total_size(src);
                        let before = errors.len();
                        copy_recursive(src, &dest, &mut p, &mut errors);
                        if errors.len() == before {
                            if let Err(e) = remove_path(src) {
                                errors.push(format!("{}: {e}", src.display()));
                            }
                        }
                    }
                    Err(e) => errors.push(format!("{}: {e}", src.display())),
                }
            } else {
                copy_recursive(src, &dest, &mut p, &mut errors);
            }
            last_dest = Some(dest);
        }
        p.finish(errors, last_dest);
    });
}

pub fn spawn_delete(paths: Vec<PathBuf>, tx: Sender<JobMsg>) {
    thread::spawn(move || {
        let mut p = Progress::new(tx, "Deleting", paths.len() as u64);
        let mut errors = Vec::new();
        for path in &paths {
            if let Err(e) = remove_path(path) {
                errors.push(format!("{}: {e}", path.display()));
            } else if is_in_trash(path) {
                let _ = fs::remove_file(trash_info_path(path));
            }
            p.add(1, path);
        }
        p.finish(errors, None);
    });
}

pub fn spawn_trash(paths: Vec<PathBuf>, tx: Sender<JobMsg>) {
    thread::spawn(move || {
        let mut p = Progress::new(tx, "Moving to trash", paths.len() as u64);
        let mut errors = Vec::new();
        for path in &paths {
            if let Err(e) = trash_path(path) {
                errors.push(format!("{}: {e}", path.display()));
            }
            p.add(1, path);
        }
        p.finish(errors, None);
    });
}

pub fn spawn_restore(paths: Vec<PathBuf>, tx: Sender<JobMsg>) {
    thread::spawn(move || {
        let mut p = Progress::new(tx, "Restoring", paths.len() as u64);
        let mut errors = Vec::new();
        for path in &paths {
            if let Err(e) = restore_from_trash(path) {
                errors.push(format!("{}: {e}", path.display()));
            }
            p.add(1, path);
        }
        p.finish(errors, None);
    });
}

pub fn spawn_empty_trash(tx: Sender<JobMsg>) {
    thread::spawn(move || {
        let p = Progress::new(tx, "Emptying trash", 1);
        let mut errors = Vec::new();
        for d in [trash_files_dir(), trash_root().join("info")] {
            if let Ok(rd) = fs::read_dir(&d) {
                for e in rd.flatten() {
                    if let Err(err) = remove_path(&e.path()) {
                        errors.push(format!("{}: {err}", e.path().display()));
                    }
                }
            }
        }
        p.finish(errors, None);
    });
}

/// Run an external command (archive tools etc.) as a background job.
pub fn spawn_command(label: String, mut cmd: Command, select: Option<PathBuf>, tx: Sender<JobMsg>) {
    thread::spawn(move || {
        let p = Progress::new(tx, &label, 1);
        let out = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).output();
        let errors = match out {
            Ok(o) if o.status.success() => vec![],
            Ok(o) => {
                let msg = String::from_utf8_lossy(&o.stderr).trim().to_string();
                vec![if msg.is_empty() { format!("exited with {}", o.status) } else { msg }]
            }
            Err(e) => vec![e.to_string()],
        };
        p.finish(errors, select);
    });
}

// ---------------------------------------------------------------------------
// Trash (freedesktop.org Trash specification, home trash only)
// ---------------------------------------------------------------------------

pub fn trash_root() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_else(|| "/tmp".into()).join(".local/share"))
        .join("Trash")
}

pub fn trash_files_dir() -> PathBuf {
    trash_root().join("files")
}

pub fn is_in_trash(p: &Path) -> bool {
    p.parent() == Some(trash_files_dir().as_path())
}

fn trash_info_path(p: &Path) -> PathBuf {
    let mut name = file_name_of(p);
    name.push(".trashinfo");
    trash_root().join("info").join(name)
}

fn percent_encode(p: &Path) -> String {
    let mut s = String::new();
    for &b in p.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}

fn percent_decode(s: &str) -> PathBuf {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    PathBuf::from(OsString::from_vec(out))
}

pub fn trash_path(p: &Path) -> io::Result<()> {
    let files = trash_files_dir();
    let info = trash_root().join("info");
    fs::create_dir_all(&files)?;
    fs::create_dir_all(&info)?;
    let abs = if p.is_absolute() { p.to_path_buf() } else { std::env::current_dir()?.join(p) };
    let base = file_name_of(&abs).to_string_lossy().into_owned();
    // Find a free name and claim it by creating the .trashinfo file atomically.
    let mut n = 1;
    let (name, mut info_file) = loop {
        let cand = if n == 1 { base.clone() } else { format!("{base}.{n}") };
        n += 1;
        if exists_nofollow(&files.join(&cand)) {
            continue;
        }
        match fs::OpenOptions::new().write(true).create_new(true).open(info.join(format!("{cand}.trashinfo"))) {
            Ok(f) => break (cand, f),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let date = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S");
    write!(info_file, "[Trash Info]\nPath={}\nDeletionDate={date}\n", percent_encode(&abs))?;
    let target = files.join(&name);
    let res = match fs::rename(&abs, &target) {
        Ok(()) => Ok(()),
        Err(e) if e.raw_os_error() == Some(libc::EXDEV) => {
            // Different file system: copy then delete.
            let (tx, _rx) = std::sync::mpsc::channel();
            let mut p = Progress::new(tx, "", 0);
            let mut errs = Vec::new();
            copy_recursive(&abs, &target, &mut p, &mut errs);
            if errs.is_empty() {
                remove_path(&abs)
            } else {
                let _ = remove_path(&target);
                Err(io::Error::other(errs.join("; ")))
            }
        }
        Err(e) => Err(e),
    };
    if res.is_err() {
        let _ = fs::remove_file(info.join(format!("{name}.trashinfo")));
    }
    res
}

/// Original location of a trashed item, from its .trashinfo file.
pub fn trash_original_path(p: &Path) -> Option<PathBuf> {
    let s = fs::read_to_string(trash_info_path(p)).ok()?;
    s.lines().find_map(|l| l.strip_prefix("Path=")).map(percent_decode)
}

pub fn trash_deletion_date(p: &Path) -> Option<String> {
    let s = fs::read_to_string(trash_info_path(p)).ok()?;
    s.lines().find_map(|l| l.strip_prefix("DeletionDate=")).map(|d| d.replace('T', " "))
}

pub fn restore_from_trash(p: &Path) -> io::Result<PathBuf> {
    let orig = trash_original_path(p).ok_or_else(|| io::Error::other("no trash info for this item"))?;
    let parent = orig.parent().unwrap_or(Path::new("/")).to_path_buf();
    fs::create_dir_all(&parent)?;
    let dest = unique_dest(&parent, &file_name_of(&orig));
    match fs::rename(p, &dest) {
        Ok(()) => {}
        Err(e) if e.raw_os_error() == Some(libc::EXDEV) => {
            let (tx, _rx) = std::sync::mpsc::channel();
            let mut pr = Progress::new(tx, "", 0);
            let mut errs = Vec::new();
            copy_recursive(p, &dest, &mut pr, &mut errs);
            if !errs.is_empty() {
                return Err(io::Error::other(errs.join("; ")));
            }
            remove_path(p)?;
        }
        Err(e) => return Err(e),
    }
    let _ = fs::remove_file(trash_info_path(p));
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_bits_follow_read_bits() {
        assert_eq!(with_exec(0o644), 0o755);
        assert_eq!(with_exec(0o600), 0o700);
        assert_eq!(with_exec(0o640), 0o750);
        assert_eq!(with_exec(0o755), 0o755);
    }

    #[test]
    fn runnable_files() {
        let dir = std::env::temp_dir().join(format!("fk-runnable-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("script.sh"), "#!/bin/sh\necho hi\n").unwrap();
        fs::write(dir.join("prog"), b"\x7fELF\x02\x01").unwrap();
        fs::write(dir.join("Tool.AppImage"), b"anything").unwrap();
        fs::write(dir.join("notes.txt"), "hello").unwrap();
        fs::write(dir.join("run.sh"), "#!/bin/sh\n").unwrap();
        fs::set_permissions(dir.join("run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
        let entries = read_dir(&dir, true).unwrap();
        let get = |n: &str| entries.iter().find(|e| e.name == n).unwrap();
        assert!(runnable(get("script.sh")));
        assert!(runnable(get("prog")));
        assert!(runnable(get("Tool.AppImage")));
        assert!(!runnable(get("notes.txt")));
        // already executable: Run is offered instead
        assert!(!runnable(get("run.sh")));
        assert!(get("run.sh").is_exec());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn natural_sort() {
        assert_eq!(natural_cmp("file2", "file10"), Ordering::Less);
        assert_eq!(natural_cmp("File", "file"), Ordering::Equal);
        assert_eq!(natural_cmp("a", "b"), Ordering::Less);
    }

    #[test]
    fn percent_roundtrip() {
        let p = Path::new("/home/me/My Files/ü%x.txt");
        assert_eq!(percent_decode(&percent_encode(p)), p);
    }

    #[test]
    fn unique_names() {
        let d = std::env::temp_dir().join(format!("fk_test_{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("a.txt"), "x").unwrap();
        fs::write(d.join("b.tar.gz"), "x").unwrap();
        assert_eq!(unique_dest(&d, OsStr::new("a.txt")), d.join("a (1).txt"));
        assert_eq!(unique_dest(&d, OsStr::new("b.tar.gz")), d.join("b (1).tar.gz"));
        assert_eq!(unique_dest(&d, OsStr::new("c")), d.join("c"));
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn modes() {
        assert_eq!(format_mode(0o755, true, false), "drwxr-xr-x");
        assert_eq!(format_mode(0o644, false, false), "-rw-r--r--");
    }
}
