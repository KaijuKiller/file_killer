//! SMB network support: scanning the local network for SMB hosts, listing
//! their shares (via `smbclient`) and mounting a share (via `gio mount`
//! / GVfs, falling back to `mount -t cifs`).

use crate::fs_ops::{current_gid, current_uid, which};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default)]
pub struct Creds {
    pub user: String,
    pub domain: String,
    pub password: String,
}

#[derive(Clone, Debug)]
pub struct SmbShare {
    pub name: String,
    pub comment: String,
}

#[derive(Clone, Debug)]
pub struct SmbHost {
    pub addr: String,
    pub name: Option<String>,
    pub shares: Vec<SmbShare>,
    pub share_status: String,
}

impl SmbHost {
    pub fn label(&self) -> String {
        match &self.name {
            Some(n) if n != &self.addr => format!("{n} ({})", self.addr),
            _ => self.addr.clone(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct MountedShare {
    pub host: String,
    pub share: String,
    pub path: PathBuf,
    pub via_gio: bool,
}

impl MountedShare {
    pub fn label(&self) -> String {
        format!("{} on {}", self.share, self.host)
    }
}

pub enum NetMsg {
    Status(String),
    Host(SmbHost),
    Shares {
        addr: String,
        result: Result<Vec<SmbShare>, String>,
    },
    ScanDone,
    Mounted(Result<MountedShare, String>),
    Unmounted(Result<PathBuf, String>),
}

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

pub struct Output {
    pub status: ExitStatus,
    pub stdout: String,
    pub stderr: String,
}

/// Run a command with piped stdio and a timeout. Never touches the terminal.
pub fn run_timeout(cmd: &mut Command, stdin_data: Option<&str>, timeout: Duration) -> Result<Output, String> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    cmd.stdin(if stdin_data.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    if let (Some(data), Some(mut stdin)) = (stdin_data, child.stdin.take()) {
        let data = data.to_string();
        thread::spawn(move || {
            let _ = stdin.write_all(data.as_bytes());
        });
    }
    let mut so = child.stdout.take().expect("piped");
    let mut se = child.stderr.take().expect("piped");
    let h1 = thread::spawn(move || {
        let mut v = Vec::new();
        let _ = so.read_to_end(&mut v);
        v
    });
    let h2 = thread::spawn(move || {
        let mut v = Vec::new();
        let _ = se.read_to_end(&mut v);
        v
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => {
                if start.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("timed out".into());
                }
                thread::sleep(Duration::from_millis(40));
            }
            Err(e) => return Err(e.to_string()),
        }
    };
    Ok(Output {
        status,
        stdout: String::from_utf8_lossy(&h1.join().unwrap_or_default()).into_owned(),
        stderr: String::from_utf8_lossy(&h2.join().unwrap_or_default()).into_owned(),
    })
}

static AUTH_COUNTER: AtomicUsize = AtomicUsize::new(0);

/// Credentials file readable only by us; removed on drop. Keeps passwords
/// out of the process list.
struct AuthFile(PathBuf);

impl AuthFile {
    fn new(c: &Creds, cifs: bool) -> Result<Self, String> {
        let dir = dirs::runtime_dir().unwrap_or_else(std::env::temp_dir);
        let path = dir.join(format!(
            "file_killer_auth_{}_{}",
            std::process::id(),
            AUTH_COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .map_err(|e| e.to_string())?;
        let body = if cifs {
            format!("username={}\npassword={}\ndomain={}\n", c.user, c.password, c.domain)
        } else {
            format!("username = {}\npassword = {}\ndomain = {}\n", c.user, c.password, c.domain)
        };
        f.write_all(body.as_bytes()).map_err(|e| e.to_string())?;
        Ok(AuthFile(path))
    }
}

impl Drop for AuthFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn last_line(s: &str) -> String {
    s.lines()
        .map(str::trim).rfind(|l| !l.is_empty())
        .unwrap_or("")
        .to_string()
}

// ---------------------------------------------------------------------------
// scanning
// ---------------------------------------------------------------------------

/// Local IPv4 networks as (network address, prefix length). Prefixes wider
/// than /24 are narrowed to the /24 around our own address to keep scans fast.
pub fn local_networks() -> Vec<(Ipv4Addr, u8)> {
    let mut nets = Vec::new();
    let push = |nets: &mut Vec<(Ipv4Addr, u8)>, ip: Ipv4Addr, prefix: u8| {
        if ip.is_loopback() || ip.is_link_local() {
            return;
        }
        let prefix = prefix.clamp(24, 30);
        let mask = u32::MAX << (32 - prefix);
        let net = Ipv4Addr::from(u32::from(ip) & mask);
        if !nets.contains(&(net, prefix)) {
            nets.push((net, prefix));
        }
    };
    if let Ok(o) = run_timeout(Command::new("ip").args(["-o", "-4", "addr", "show"]), None, Duration::from_secs(2)) {
        for line in o.stdout.lines() {
            let mut it = line.split_whitespace();
            while let Some(tok) = it.next() {
                if tok == "inet" {
                    if let Some(cidr) = it.next() {
                        let mut parts = cidr.split('/');
                        let ip = parts.next().and_then(|s| s.parse::<Ipv4Addr>().ok());
                        let pfx = parts.next().and_then(|s| s.parse::<u8>().ok()).unwrap_or(24);
                        if let Some(ip) = ip {
                            push(&mut nets, ip, pfx);
                        }
                    }
                }
            }
        }
    }
    if nets.is_empty() {
        // Fallback: the address used for the default route (no packet is sent).
        if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
            if sock.connect("8.8.8.8:80").is_ok() {
                if let Ok(SocketAddr::V4(a)) = sock.local_addr() {
                    push(&mut nets, *a.ip(), 24);
                }
            }
        }
    }
    nets
}

fn port_open(ip: Ipv4Addr, port: u16, timeout: Duration) -> bool {
    TcpStream::connect_timeout(&SocketAddr::from((ip, port)), timeout).is_ok()
}

/// Hosts advertising SMB through mDNS / Avahi (when `avahi-browse` exists).
fn avahi_hosts() -> HashMap<Ipv4Addr, String> {
    let mut map = HashMap::new();
    if !which("avahi-browse") {
        return map;
    }
    let Ok(o) = run_timeout(
        Command::new("avahi-browse").args(["-tprk", "_smb._tcp"]),
        None,
        Duration::from_secs(4),
    ) else {
        return map;
    };
    for line in o.stdout.lines() {
        // =;eth0;IPv4;NAME;_smb._tcp;local;host.local;192.168.1.5;445;
        let f: Vec<&str> = line.split(';').collect();
        if f.first() == Some(&"=") && f.len() > 7 {
            if let Ok(ip) = f[7].parse::<Ipv4Addr>() {
                let name = f[6].trim_end_matches(".local").to_string();
                map.insert(ip, name);
            }
        }
    }
    map
}

fn resolve_name(ip: Ipv4Addr) -> Option<String> {
    if which("getent") {
        if let Ok(o) = run_timeout(Command::new("getent").args(["hosts", &ip.to_string()]), None, Duration::from_secs(1)) {
            if let Some(n) = o.stdout.split_whitespace().nth(1) {
                return Some(n.to_string());
            }
        }
    }
    if which("nmblookup") {
        if let Ok(o) = run_timeout(Command::new("nmblookup").args(["-A", &ip.to_string()]), None, Duration::from_secs(2)) {
            for l in o.stdout.lines() {
                if l.contains("<00>") && !l.contains("<GROUP>") {
                    if let Some(n) = l.split_whitespace().next() {
                        return Some(n.to_string());
                    }
                }
            }
        }
    }
    None
}

/// Scan the local network(s) for SMB servers on a background thread.
pub fn start_scan(tx: Sender<NetMsg>) {
    thread::spawn(move || {
        let nets = local_networks();
        let avahi = thread::spawn(avahi_hosts);
        let mut candidates = Vec::new();
        for (net, prefix) in &nets {
            let base = u32::from(*net);
            let count = 1u32 << (32 - prefix);
            for i in 1..count.saturating_sub(1) {
                candidates.push(Ipv4Addr::from(base + i));
            }
        }
        let desc = nets
            .iter()
            .map(|(n, p)| format!("{n}/{p}"))
            .collect::<Vec<_>>()
            .join(", ");
        let _ = tx.send(NetMsg::Status(if nets.is_empty() {
            "No IPv4 network found; checking mDNS only…".into()
        } else {
            format!("Scanning {desc} for SMB servers…")
        }));

        let queue = Arc::new(Mutex::new(candidates));
        let found = Arc::new(Mutex::new(Vec::<Ipv4Addr>::new()));
        let workers: Vec<_> = (0..64)
            .map(|_| {
                let q = queue.clone();
                let f = found.clone();
                thread::spawn(move || loop {
                    let Some(ip) = q.lock().unwrap().pop() else { break };
                    let t = Duration::from_millis(350);
                    if port_open(ip, 445, t) || port_open(ip, 139, t) {
                        f.lock().unwrap().push(ip);
                    }
                })
            })
            .collect();
        for w in workers {
            let _ = w.join();
        }
        let mut hosts: Vec<Ipv4Addr> = found.lock().unwrap().clone();
        let names = avahi.join().unwrap_or_default();
        for ip in names.keys() {
            if !hosts.contains(ip) {
                hosts.push(*ip);
            }
        }
        hosts.sort();

        if hosts.is_empty() {
            let _ = tx.send(NetMsg::Status("No SMB servers found. Use \"Connect to server…\" to enter an address.".into()));
            let _ = tx.send(NetMsg::ScanDone);
            return;
        }
        let _ = tx.send(NetMsg::Status(format!("Found {} SMB server(s). Listing shares…", hosts.len())));

        let handles: Vec<_> = hosts
            .into_iter()
            .map(|ip| {
                let tx = tx.clone();
                let avahi_name = names.get(&ip).cloned();
                thread::spawn(move || {
                    let name = avahi_name.or_else(|| resolve_name(ip));
                    let addr = ip.to_string();
                    let _ = tx.send(NetMsg::Host(SmbHost {
                        addr: addr.clone(),
                        name,
                        shares: vec![],
                        share_status: "listing shares…".into(),
                    }));
                    let result = list_shares(&addr, None);
                    let _ = tx.send(NetMsg::Shares { addr, result });
                })
            })
            .collect();
        for h in handles {
            let _ = h.join();
        }
        let _ = tx.send(NetMsg::Status("Scan complete.".into()));
        let _ = tx.send(NetMsg::ScanDone);
    });
}

/// List the disk shares of a host. Anonymous when `creds` is None or has no user.
pub fn list_shares(host: &str, creds: Option<&Creds>) -> Result<Vec<SmbShare>, String> {
    if !which("smbclient") {
        return Err("smbclient not installed – select a host and type the share name".into());
    }
    let mut cmd = Command::new("smbclient");
    cmd.arg("-L").arg(format!("//{host}")).arg("-g");
    // Keeps the temporary credentials file alive until smbclient has run.
    let _auth = match creds {
        Some(c) if !c.user.is_empty() => {
            let a = AuthFile::new(c, false)?;
            cmd.arg("-A").arg(&a.0);
            Some(a)
        }
        _ => {
            cmd.arg("-N");
            None
        }
    };
    let o = run_timeout(&mut cmd, None, Duration::from_secs(10))?;
    let mut shares = Vec::new();
    for line in o.stdout.lines() {
        let f: Vec<&str> = line.splitn(3, '|').collect();
        if f.len() >= 2 && f[0] == "Disk" && !f[1].ends_with('$') {
            shares.push(SmbShare {
                name: f[1].to_string(),
                comment: f.get(2).unwrap_or(&"").to_string(),
            });
        }
    }
    if shares.is_empty() && !o.status.success() {
        let msg = last_line(&o.stdout);
        let msg = if msg.is_empty() { last_line(&o.stderr) } else { msg };
        return Err(if msg.contains("NT_STATUS_ACCESS_DENIED") || msg.contains("LOGON_FAILURE") {
            "login required – select to enter credentials".into()
        } else {
            msg
        });
    }
    Ok(shares)
}

pub fn spawn_list_shares(host: String, creds: Creds, tx: Sender<NetMsg>) {
    thread::spawn(move || {
        let result = list_shares(&host, Some(&creds));
        let _ = tx.send(NetMsg::Shares { addr: host, result });
    });
}

// ---------------------------------------------------------------------------
// mounting
// ---------------------------------------------------------------------------

fn gvfs_dir() -> PathBuf {
    PathBuf::from(format!("/run/user/{}/gvfs", current_uid()))
}

fn gio_local_path(uri: &str, host: &str, share: &str) -> Option<PathBuf> {
    if let Ok(o) = run_timeout(Command::new("gio").args(["info", uri]), None, Duration::from_secs(5)) {
        for l in o.stdout.lines() {
            if let Some(p) = l.trim().strip_prefix("local path:") {
                let p = PathBuf::from(p.trim());
                if p.exists() {
                    return Some(p);
                }
            }
        }
    }
    let want_server = format!("server={}", host.to_lowercase());
    let want_share = format!("share={}", share.to_lowercase());
    fs::read_dir(gvfs_dir()).ok()?.flatten().find_map(|e| {
        let n = e.file_name().to_string_lossy().to_lowercase();
        (n.starts_with("smb-share:") && n.contains(&want_server) && n.contains(&want_share)).then(|| e.path())
    })
}

fn sanitize(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '.' { c } else { '_' })
        .collect()
}

pub fn mount_share(host: &str, share: &str, c: &Creds) -> Result<MountedShare, String> {
    let uri = format!("smb://{host}/{share}");
    let mut errors = Vec::new();

    if which("gio") {
        let mut cmd = Command::new("gio");
        cmd.arg("mount");
        let input = if c.user.is_empty() {
            cmd.arg("-a");
            String::new()
        } else {
            let dom = if c.domain.is_empty() { "WORKGROUP" } else { &c.domain };
            // gio prompts: User, Domain, Password (in that order)
            format!("{}\n{}\n{}\n", c.user, dom, c.password)
        };
        cmd.arg(&uri);
        match run_timeout(&mut cmd, Some(&input), Duration::from_secs(30)) {
            Ok(o) => {
                let already = o.stderr.to_lowercase().contains("already mounted");
                if o.status.success() || already {
                    if let Some(path) = gio_local_path(&uri, host, share) {
                        return Ok(MountedShare {
                            host: host.into(),
                            share: share.into(),
                            path,
                            via_gio: true,
                        });
                    }
                    errors.push("gio: mounted, but no local path (is gvfs-fuse running?)".to_string());
                } else {
                    let msg = last_line(&o.stderr);
                    errors.push(format!("gio: {}", if msg.is_empty() { o.status.to_string() } else { msg.trim_start_matches("gio: ").to_string() }));
                }
            }
            Err(e) => errors.push(format!("gio: {e}")),
        }
    }

    let has_cifs = which("mount.cifs") || Path::new("/sbin/mount.cifs").exists() || Path::new("/usr/sbin/mount.cifs").exists();
    if has_cifs {
        let mp = dirs::data_local_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("file_killer")
            .join("mnt")
            .join(format!("{}_{}", sanitize(host), sanitize(share)));
        fs::create_dir_all(&mp).map_err(|e| e.to_string())?;
        let auth = if c.user.is_empty() { None } else { Some(AuthFile::new(c, true)?) };
        let mut opts = format!("uid={},gid={},iocharset=utf8", current_uid(), current_gid());
        match &auth {
            Some(a) => opts.push_str(&format!(",credentials={}", a.0.display())),
            None => opts.push_str(",guest"),
        }
        let mut cmd = if current_uid() == 0 {
            Command::new("mount")
        } else {
            let mut c = Command::new("sudo");
            c.args(["-n", "mount"]);
            c
        };
        cmd.args(["-t", "cifs"])
            .arg(format!("//{host}/{share}"))
            .arg(&mp)
            .args(["-o", &opts]);
        match run_timeout(&mut cmd, None, Duration::from_secs(30)) {
            Ok(o) if o.status.success() => {
                return Ok(MountedShare {
                    host: host.into(),
                    share: share.into(),
                    path: mp,
                    via_gio: false,
                })
            }
            Ok(o) => {
                let _ = fs::remove_dir(&mp);
                let msg = last_line(&o.stderr);
                errors.push(format!(
                    "mount.cifs: {}",
                    if msg.contains("password is required") { "needs root (sudo without password not available)".into() } else { msg }
                ));
            }
            Err(e) => {
                let _ = fs::remove_dir(&mp);
                errors.push(format!("mount.cifs: {e}"))
            }
        }
    }

    if errors.is_empty() {
        Err("no mount helper found: install gvfs (gio) or cifs-utils".into())
    } else {
        Err(errors.join(" | "))
    }
}

pub fn spawn_mount(host: String, share: String, creds: Creds, tx: Sender<NetMsg>) {
    thread::spawn(move || {
        let _ = tx.send(NetMsg::Mounted(mount_share(&host, &share, &creds)));
    });
}

pub fn spawn_unmount(m: MountedShare, tx: Sender<NetMsg>) {
    thread::spawn(move || {
        let res = if m.via_gio {
            run_timeout(
                Command::new("gio").args(["mount", "-u", &format!("smb://{}/{}", m.host, m.share)]),
                None,
                Duration::from_secs(20),
            )
        } else {
            let mut cmd = if current_uid() == 0 {
                Command::new("umount")
            } else {
                let mut c = Command::new("sudo");
                c.args(["-n", "umount"]);
                c
            };
            cmd.arg(&m.path);
            run_timeout(&mut cmd, None, Duration::from_secs(20))
        };
        let r = match res {
            Ok(o) if o.status.success() => {
                if !m.via_gio {
                    let _ = fs::remove_dir(&m.path);
                }
                Ok(m.path)
            }
            Ok(o) => Err(last_line(&o.stderr)),
            Err(e) => Err(e),
        };
        let _ = tx.send(NetMsg::Unmounted(r));
    });
}

/// SMB shares already mounted (CIFS mounts and GVfs smb-share mounts).
pub fn existing_mounts() -> Vec<MountedShare> {
    let mut out = Vec::new();
    if let Ok(s) = fs::read_to_string("/proc/mounts") {
        for l in s.lines() {
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() >= 3 && (f[2] == "cifs" || f[2] == "smb3") {
                let src = f[0].trim_start_matches("//").replace("\\040", " ");
                let mut parts = src.splitn(2, '/');
                let host = parts.next().unwrap_or("").to_string();
                let share = parts.next().unwrap_or("").to_string();
                out.push(MountedShare {
                    host,
                    share,
                    path: PathBuf::from(f[1].replace("\\040", " ")),
                    via_gio: false,
                });
            }
        }
    }
    if let Ok(rd) = fs::read_dir(gvfs_dir()) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if let Some(rest) = n.strip_prefix("smb-share:") {
                let mut host = String::new();
                let mut share = String::new();
                for kv in rest.split(',') {
                    if let Some(v) = kv.strip_prefix("server=") {
                        host = v.to_string();
                    } else if let Some(v) = kv.strip_prefix("share=") {
                        share = v.to_string();
                    }
                }
                out.push(MountedShare { host, share, path: e.path(), via_gio: true });
            }
        }
    }
    out
}

/// Parse "smb://host/share", "//host/share", "\\host\share" or "host".
pub fn parse_smb_address(s: &str) -> Option<(String, Option<String>)> {
    let s = s.trim();
    let s = s.strip_prefix("smb://").unwrap_or(s);
    let s = s.replace('\\', "/");
    let s = s.trim_start_matches('/');
    let mut parts = s.splitn(2, '/');
    let host = parts.next()?.trim().to_string();
    if host.is_empty() {
        return None;
    }
    let share = parts
        .next()
        .map(|x| x.trim_matches('/').to_string())
        .filter(|x| !x.is_empty());
    Some((host, share))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parse_addr() {
        assert_eq!(parse_smb_address("smb://nas/media"), Some(("nas".into(), Some("media".into()))));
        assert_eq!(parse_smb_address("\\\\nas\\media"), Some(("nas".into(), Some("media".into()))));
        assert_eq!(parse_smb_address("192.168.1.2"), Some(("192.168.1.2".into(), None)));
        assert_eq!(parse_smb_address(""), None);
    }
}
