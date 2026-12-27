//! Process and main-window facts for the games thread. No icons, file
//! descriptions or app names. Only shared executables need a title.

use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Process {
    pub pid: u32,
    pub id: String,
    pub path: PathBuf,
    pub foreground: bool,
    pub window: Option<Window>,
}

/// A program's main window, also while minimized or on another desktop.
pub struct Window {
    pub area: u64,
    pub fullscreen: bool,
    pub capturable: bool,
    pub title: String,
}

/// A session-only app id for one game among several using the same program.
pub fn instance(pid: u32, app: &str) -> String {
    let (_, app) = split(app);
    format!("pid:{pid}:{app}")
}

pub(crate) fn split(id: &str) -> (Option<u32>, &str) {
    if let Some((pid, app)) = id.strip_prefix("pid:").and_then(|s| s.split_once(':'))
        && let Ok(pid) = pid.parse()
    {
        return (Some(pid), app);
    }
    (None, id)
}

pub(crate) fn matches(id: &str, pid: u32, app: &str) -> bool {
    let (wanted, name) = split(id);
    wanted.is_none_or(|p| p == pid) && name.eq_ignore_ascii_case(app)
}

#[derive(Default)]
pub struct Scan {
    #[cfg(target_os = "linux")]
    pub(crate) wine: std::collections::HashMap<u32, PathBuf>,
    #[cfg(target_os = "linux")]
    pub(crate) all_windows: bool,
    #[cfg(target_os = "windows")]
    com: bool,
}

impl Scan {
    pub fn poll(&mut self, needs_title: fn(&str, &Path) -> bool) -> Vec<Process> {
        #[cfg(target_os = "windows")]
        {
            if !self.com {
                crate::win::system::com_init();
                self.com = true;
            }
            crate::win::system::running(needs_title)
        }
        #[cfg(target_os = "macos")]
        {
            objc2::rc::autoreleasepool(|_| crate::mac::windows::running(needs_title))
        }
        #[cfg(target_os = "linux")]
        {
            crate::linux::apps::running(self, needs_title)
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
        {
            let _ = needs_title;
            Vec::new()
        }
    }

    /// Whether the last poll could tell that a program has no window. Not on
    /// Linux where the desktop keeps some windows, or whose they are, to
    /// itself (GNOME's native Wayland ones).
    pub fn sees_windows(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            self.all_windows
        }
        #[cfg(not(target_os = "linux"))]
        true
    }

    /// Only needed to break a tie between open games.
    pub fn playing(&mut self) -> Vec<u32> {
        #[cfg(target_os = "windows")]
        {
            if !self.com {
                crate::win::system::com_init();
                self.com = true;
            }
            crate::win::system::playing_pids()
        }
        #[cfg(target_os = "linux")]
        {
            crate::linux::audio::playing_pids()
        }
        #[cfg(not(any(target_os = "windows", target_os = "linux")))]
        Vec::new()
    }
}
