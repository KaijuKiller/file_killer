//! Plugged-in drives: USB drives and SD cards that the desktop mounted (udisks2
//! mounts them under /run/media/<user>/ or /media/), and ejecting them with
//! `udisksctl` (unmount, then power off), which needs no password at the
//! computer.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;
use std::thread;

use crate::fs_ops::which;
use crate::network::NetMsg;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Sd,
    Usb,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drive {
    pub label: String,
    pub path: PathBuf,
    /// The mounted block device, e.g. /dev/sdb1 or /dev/mmcblk0p1.
    pub device: String,
    pub kind: Kind,
}

impl Drive {
    pub fn icon(&self) -> &'static str {
        match self.kind {
            Kind::Sd => "▣",
            Kind::Usb => "▤",
        }
    }
}

/// Whether file_killer can eject drives here (udisks2's command is installed).
pub fn can_eject() -> bool {
    which("udisksctl")
}

/// Whether a mount point is where the desktop mounts removable drives.
pub fn is_drive_mount(mount_point: &str) -> bool {
    mount_point.starts_with("/run/media/") || mount_point.starts_with("/media/")
}

/// Drives mounted by the desktop, in /proc/mounts order.
pub fn list() -> Vec<Drive> {
    parse(&fs::read_to_string("/proc/mounts").unwrap_or_default(), &sd_by_sysfs)
}

fn parse(mounts: &str, is_sd: &dyn Fn(&str) -> bool) -> Vec<Drive> {
    let mut out = Vec::new();
    for l in mounts.lines() {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() < 3 || !f[0].starts_with("/dev/") {
            continue;
        }
        let mp = unescape(f[1]);
        if !is_drive_mount(&mp) || mp.contains("/file_killer/") || out.iter().any(|d: &Drive| d.path == Path::new(&mp))
        {
            continue;
        }
        let path = PathBuf::from(&mp);
        let label = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| mp.clone());
        let name = f[0].trim_start_matches("/dev/");
        let kind = if name.starts_with("mmcblk") || is_sd(name) { Kind::Sd } else { Kind::Usb };
        out.push(Drive { label, path, device: f[0].to_string(), kind });
    }
    out
}

/// /proc/mounts writes spaces, tabs, newlines and backslashes as octal escapes.
fn unescape(s: &str) -> String {
    s.replace("\\040", " ").replace("\\011", "\t").replace("\\012", "\n").replace("\\134", "\\")
}

/// The whole disk a partition belongs to (sdb for sdb1), or the name itself.
fn disk_of(name: &str) -> String {
    let sys = Path::new("/sys/class/block").join(name);
    if sys.join("partition").exists() {
        if let Some(parent) = fs::canonicalize(&sys).ok().and_then(|p| p.parent().map(Path::to_path_buf)) {
            if let Some(n) = parent.file_name() {
                return n.to_string_lossy().into_owned();
            }
        }
    }
    name.to_string()
}

/// A USB card reader shows up as an ordinary disk; its model usually says so.
fn sd_by_sysfs(name: &str) -> bool {
    let model = fs::read_to_string(Path::new("/sys/class/block").join(disk_of(name)).join("device/model"))
        .unwrap_or_default()
        .to_lowercase();
    ["sd", "card", "mmc", "reader"].iter().any(|w| model.split(|c: char| !c.is_alphanumeric()).any(|t| t == *w))
}

/// Programs with files open (or their current folder) on the drive.
pub fn users_of(path: &Path) -> Vec<String> {
    let me = std::process::id().to_string();
    let mut names = BTreeSet::new();
    let Ok(procs) = fs::read_dir("/proc") else { return vec![] };
    for p in procs.flatten() {
        let pid = p.file_name().to_string_lossy().into_owned();
        if !pid.bytes().all(|b| b.is_ascii_digit()) || pid == me {
            continue;
        }
        let dir = p.path();
        let on = |l: PathBuf| l.starts_with(path);
        let busy = fs::read_link(dir.join("cwd")).map(on).unwrap_or(false)
            || fs::read_dir(dir.join("fd"))
                .map(|fds| fds.flatten().any(|fd| fs::read_link(fd.path()).map(on).unwrap_or(false)))
                .unwrap_or(false);
        if busy {
            if let Ok(c) = fs::read_to_string(dir.join("comm")) {
                names.insert(c.trim().to_string());
            }
        }
    }
    names.into_iter().collect()
}

fn udisksctl(args: &[&str]) -> Result<(), String> {
    let o = Command::new("udisksctl").args(args).arg("--no-user-interaction").output().map_err(|e| e.to_string())?;
    if o.status.success() {
        Ok(())
    } else {
        let e = String::from_utf8_lossy(&o.stderr).trim().to_string();
        Err(if e.is_empty() { format!("udisksctl {} failed", args[0]) } else { e })
    }
}

/// Unmount the drive, then power it off so it's safe to pull out. Ok holds the
/// message to show; Err says why not, naming what keeps it busy.
pub fn eject(d: &Drive) -> Result<String, String> {
    if let Err(e) = udisksctl(&["unmount", "-b", &d.device]) {
        let lower = e.to_lowercase();
        if lower.contains("busy") || lower.contains("in use") {
            let users = users_of(&d.path);
            return Err(if users.is_empty() {
                format!("{} is in use · close what's using it and press e again", d.label)
            } else {
                format!("{} is in use ({} has files open) · close it and press e again", d.label, users.join(", "))
            });
        }
        return Err(format!("Couldn't eject {}: {e}", d.label));
    }
    let disk = format!("/dev/{}", disk_of(d.device.trim_start_matches("/dev/")));
    // A disk with another partition still mounted can't power off; it's
    // still safe to remove this one's files, so say what happened.
    Ok(match udisksctl(&["power-off", "-b", &disk]) {
        Ok(()) => format!("{} ejected · safe to remove", d.label),
        Err(_) => format!("{} unmounted · safe to remove", d.label),
    })
}

pub fn spawn_eject(d: Drive, tx: Sender<NetMsg>) {
    thread::spawn(move || {
        let _ = tx.send(NetMsg::Ejected(eject(&d)));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOUNTS: &str = "\
/dev/nvme0n1p2 / ext4 rw 0 0
/dev/sdb1 /run/media/kai/USB\\040STICK vfat rw 0 0
/dev/mmcblk0p1 /run/media/kai/SDCARD exfat rw 0 0
/dev/sdc1 /media/CARD ext4 rw 0 0
/dev/sdd1 /mnt/backup ext4 rw 0 0
//nas/share /run/media/kai/share cifs rw 0 0
";

    #[test]
    fn finds_desktop_mounted_drives_only() {
        let d = parse(MOUNTS, &|n| n == "sdc1");
        let labels: Vec<&str> = d.iter().map(|d| d.label.as_str()).collect();
        assert_eq!(labels, ["USB STICK", "SDCARD", "CARD"]);
        assert_eq!(d[0].kind, Kind::Usb);
        assert_eq!(d[1].kind, Kind::Sd);
        assert_eq!(d[2].kind, Kind::Sd);
        assert_eq!(d[1].device, "/dev/mmcblk0p1");
    }

    #[test]
    fn drive_mount_points() {
        assert!(is_drive_mount("/run/media/kai/X"));
        assert!(is_drive_mount("/media/X"));
        assert!(!is_drive_mount("/mnt/X"));
    }
}
