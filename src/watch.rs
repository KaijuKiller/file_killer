//! Keeps the file list current when files change outside file_killer.
//!
//! The folder on screen is watched with the OS's change notifications
//! (inotify on Linux, through the `notify` crate). Bursts of events, such as
//! a large copy, are folded into one reload: it happens once things are
//! quiet for a moment, or after a second at most while changes keep coming.
//! A cheap check of the folder's modification time every two seconds covers
//! network shares, where notifications don't arrive. The same check watches
//! /proc/mounts so the Devices list follows drives being plugged in or out.

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

/// Reload once events stop for this long…
const QUIET: Duration = Duration::from_millis(250);
/// …or after this long while they keep coming.
const MAX_WAIT: Duration = Duration::from_secs(1);
/// How often the folder's modification time and the mount table are checked.
const POLL: Duration = Duration::from_secs(2);

pub struct DirWatch {
    watcher: Option<RecommendedWatcher>,
    watched: Option<PathBuf>,
    dirty: Arc<AtomicBool>,
    first: Option<Instant>,
    last: Option<Instant>,
    stamp: Option<SystemTime>,
    next_poll: Instant,
    mounts: u64,
}

/// What `poll` found.
#[derive(Default, Debug, PartialEq, Eq)]
pub struct Due {
    /// The watched folder changed: reload it.
    pub folder: bool,
    /// The mount table changed: rebuild the Devices list.
    pub mounts: bool,
}

fn mtime(dir: &Path) -> Option<SystemTime> {
    fs::metadata(dir).and_then(|m| m.modified()).ok()
}

fn mounts_hash() -> u64 {
    let mut h = DefaultHasher::new();
    fs::read_to_string("/proc/mounts").unwrap_or_default().hash(&mut h);
    h.finish()
}

impl DirWatch {
    pub fn new() -> Self {
        let dirty = Arc::new(AtomicBool::new(false));
        let flag = dirty.clone();
        // Reading files (previews, thumbnails, listing the folder) only
        // produces Access events, which are ignored so they can't loop.
        let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if let Ok(ev) = res {
                if !matches!(ev.kind, EventKind::Access(_)) {
                    flag.store(true, Ordering::Relaxed);
                }
            }
        })
        .ok();
        DirWatch {
            watcher,
            watched: None,
            dirty,
            first: None,
            last: None,
            stamp: None,
            next_poll: Instant::now() + POLL,
            mounts: mounts_hash(),
        }
    }

    /// Watch `dir` (the folder now on screen) instead of the previous one.
    pub fn follow(&mut self, dir: &Path) {
        if self.watched.as_deref() == Some(dir) {
            self.stamp = mtime(dir);
            return;
        }
        if let (Some(w), Some(old)) = (self.watcher.as_mut(), self.watched.as_ref()) {
            let _ = w.unwatch(old);
        }
        if let Some(w) = self.watcher.as_mut() {
            // A failure (e.g. the inotify watch limit) leaves the 2-second check.
            let _ = w.watch(dir, RecursiveMode::NonRecursive);
        }
        self.watched = Some(dir.to_path_buf());
        self.stamp = mtime(dir);
        self.dirty.store(false, Ordering::Relaxed);
        self.first = None;
        self.last = None;
    }

    /// Call often (every loop of the UI). Says what needs reloading now.
    pub fn poll(&mut self) -> Due {
        let now = Instant::now();
        let mut due = Due::default();
        if self.dirty.swap(false, Ordering::Relaxed) {
            self.first.get_or_insert(now);
            self.last = Some(now);
        }
        if let (Some(first), Some(last)) = (self.first, self.last) {
            if now.duration_since(last) >= QUIET || now.duration_since(first) >= MAX_WAIT {
                due.folder = true;
                self.first = None;
                self.last = None;
            }
        }
        if now >= self.next_poll {
            self.next_poll = now + POLL;
            if let Some(dir) = &self.watched {
                let m = mtime(dir);
                if m != self.stamp {
                    due.folder = true;
                }
            }
            let h = mounts_hash();
            if h != self.mounts {
                self.mounts = h;
                due.mounts = true;
            }
        }
        if due.folder {
            if let Some(dir) = &self.watched {
                self.stamp = mtime(dir);
            }
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread::sleep;

    fn wait_for_reload(w: &mut DirWatch) -> bool {
        // events arrive on another thread; give them up to ~3 s
        for _ in 0..60 {
            if w.poll().folder {
                return true;
            }
            sleep(Duration::from_millis(50));
        }
        false
    }

    #[test]
    fn notices_new_changed_and_removed_files() {
        let d = std::env::temp_dir().join(format!("fk_watch_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let mut w = DirWatch::new();
        w.follow(&d);
        assert!(!w.poll().folder, "nothing changed yet");

        fs::write(d.join("new.txt"), "a").unwrap();
        assert!(wait_for_reload(&mut w), "a new file");

        fs::write(d.join("new.txt"), "longer content").unwrap();
        assert!(wait_for_reload(&mut w), "a modified file");

        fs::read_to_string(d.join("new.txt")).unwrap();
        let _ = fs::read_dir(&d).unwrap().count();
        sleep(Duration::from_millis(400));
        assert!(!w.poll().folder, "reading files must not trigger a reload");

        fs::remove_file(d.join("new.txt")).unwrap();
        assert!(wait_for_reload(&mut w), "a removed file");
        fs::remove_dir_all(&d).unwrap();
    }
}
