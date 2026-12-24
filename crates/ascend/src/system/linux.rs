//! What ascend asks of Linux about the machine's processes.

use std::io::Result;
use std::path::{Path, PathBuf};

/// The folder `pid` plays in.
pub fn folder(pid: i32) -> Result<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/cwd"))
}

/// What `pid` reads its keys from.
pub fn terminal(pid: i32) -> Result<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/fd/0"))
}

/// A line of what Linux tells of a process, after its name.
pub fn status(pid: i32, what: &str) -> Option<String> {
    let all = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let line = all.lines().find_map(|l| l.strip_prefix(what))?;
    Some(line.trim().to_owned())
}

/// The process that started `pid`.
pub fn parent(pid: i32) -> Option<i32> {
    status(pid, "PPid:")?.parse().ok()
}

pub fn lives(pid: i32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

/// The processes of this machine that play NetHack.
pub fn running() -> Vec<i32> {
    let named = |pid: &i32| {
        let name = std::fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default();
        let at = terminal(*pid).unwrap_or_default();
        name.starts_with("nethack") && at.starts_with("/dev")
    };
    processes().filter(named).collect()
}

/// All processes of this machine.
pub fn processes() -> impl Iterator<Item = i32> {
    let all = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    all.filter_map(|e| e.file_name().to_str()?.parse().ok())
}
