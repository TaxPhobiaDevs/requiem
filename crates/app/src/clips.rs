//! The clip library on disk: find finished clips (and screenshots) and hand
//! them off to the OS file manager or default player.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use chrono::{DateTime, Local, NaiveDate, NaiveDateTime};

const VIDEO_EXTS: &[&str] = &["mp4", "mkv", "mov", "webm", "avi"];
/// Pictures: screenshots, ours or put in the library some other way.
const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp"];

/// Whether the file at `path` is a video the library shows.
pub fn is_video(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| VIDEO_EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Whether the file at `path` is a picture (a screenshot), not a video.
pub fn is_image(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| IMAGE_EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

#[derive(Debug, Clone)]
pub struct Clip {
    pub path: PathBuf,
    pub name: String,
    pub modified: SystemTime,
    /// When the file itself was written. A saved edit keeps the clip's
    /// modified time (its date in the library) but is a new file: caches
    /// tell the two apart by this.
    pub created: Option<SystemTime>,
    pub size_bytes: u64,
    /// Permanent id from the file's metadata, once the clip has been edited.
    pub id: Option<String>,
    /// The untouched recording, when this clip is an edit of it.
    pub original: Option<PathBuf>,
    /// The library's folder it's in (its game's), if it isn't loose in the library.
    pub folder: Option<String>,
    /// What's kept beside it, in bytes: an edited clip's untouched original
    /// and its edit (`.requiem/<id>/`). 0 for a clip never edited.
    pub kept_bytes: u64,
}

impl Clip {
    /// A screenshot, not a video.
    pub fn is_image(&self) -> bool {
        is_image(&self.path)
    }

    /// When the clip was captured: parsed from our `clip_YYYY-MM-DD_HH-MM-SS` names
    /// (stable even if the file is copied), else the file's modified time.
    pub fn captured_at(&self) -> NaiveDateTime {
        self.own_timestamp()
            .unwrap_or_else(|| DateTime::<Local>::from(self.modified).naive_local())
    }

    /// Timestamp from our own names: `clip_…`/`recording_…`/`screenshot_…` +
    /// `YYYY-MM-DD_HH-MM-SS`, optionally followed by a suffix (e.g. ` (edit)`
    /// on an edited copy).
    fn own_timestamp(&self) -> Option<NaiveDateTime> {
        own_name(&self.path.file_stem()?.to_string_lossy()).map(|n| n.at)
    }

    pub fn day(&self) -> NaiveDate {
        self.captured_at().date()
    }

    /// The name shown and edited when renaming: the title for our own
    /// timestamped names, so the default reads "14.51.01" rather than
    /// "clip_2026-10-01_14-51-01".
    pub fn editable_name(&self) -> String {
        sanitize_name(&self.title())
    }

    /// The clip's whole title: the capture time for our own clips, the file
    /// name otherwise.
    pub fn title(&self) -> String {
        title_for_stem(&self.path.file_stem().unwrap_or_default().to_string_lossy())
    }

    /// What its card calls it ([`card_name`]).
    pub fn card_name(&self) -> CardName {
        card_name(&self.path.file_stem().unwrap_or_default().to_string_lossy())
    }

    /// Human-readable size, e.g. "1.4 GB".
    pub fn human_size(&self) -> String {
        human_bytes(self.size_bytes)
    }
}

/// A size as a clip's is shown: "1.4 GB", "312 MB", "48 KB".
pub fn human_bytes(bytes: u64) -> String {
    let b = bytes as f64;
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.0} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{b} B")
    }
}

#[cfg(test)]
pub fn scan(lib: &Path) -> Vec<Clip> {
    scan_with_stamp(lib).0
}

/// The library's clips, newest first, from its root and one level of folders.
/// Record each directory's time before reading it so the next poll sees
/// changes that occurred during the scan.
pub fn scan_with_stamp(lib: &Path) -> (Vec<Clip>, Vec<Option<SystemTime>>) {
    // Only edited clips have ids; skip reading metadata when nothing's been edited.
    let any_edits = lib.join(crate::store::DIR).is_dir();
    let mut ids = Ids::of(lib);
    let root_time = modified(lib);
    let mut folders = Vec::new();
    let root = entries(lib).filter(|entry| {
        if let Some(name) = game_folder(entry) {
            folders.push(name);
            return false;
        }
        true
    });
    let mut clips = scan_dir(lib, root, None, any_edits, &mut ids);
    let mut stamps = Vec::with_capacity(folders.len());
    for folder in folders {
        let dir = lib.join(&folder);
        let time = modified(&dir);
        clips.extend(scan_dir(lib, entries(&dir), Some(&folder), any_edits, &mut ids));
        stamps.push((folder, time));
    }
    ids.keep();
    // The time is read from the name: once a clip, not at every comparison.
    clips.sort_by_cached_key(|c| std::cmp::Reverse(c.captured_at()));
    stamps.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    let stamp = std::iter::once(root_time).chain(stamps.into_iter().map(|(_, time)| time)).collect();
    (clips, stamp)
}

/// Ids read from the clips' files ([`crate::store::read_id`]), by path, with
/// the file as it was then ([`Stamp`]), so a scan reads the id again only
/// from a file that's new or changed since the last. Reading one opens the
/// file's index (`moov`), or runs ffprobe on a file that isn't MP4; a scan
/// read every clip's, and every clip saved rescans the library one to three
/// times. (What's kept beside an edited clip, its original and its folder's
/// size, is still looked up on every scan: that changes without the clip.)
static IDS: Mutex<BTreeMap<PathBuf, (Stamp, Option<String>)>> = Mutex::new(BTreeMap::new());

/// What tells a file from the one an id was read from: its size, and when
/// it was modified and made, as the thumbnails' cache tells them apart. A
/// saved edit is a new file renamed into the clip's place, which on NTFS
/// keeps the made time (the name's, through tunneling) and is given the
/// modified time back (`keep_date`): its size is what tells it apart, and an
/// edit is encoded afresh, all but never the same size to the byte.
type Stamp = (u64, Option<SystemTime>, Option<SystemTime>);

/// The ids of one library's clips known from the last scan, and those seen
/// in this one.
struct Ids {
    known: BTreeMap<PathBuf, (Stamp, Option<String>)>,
    seen: BTreeMap<PathBuf, (Stamp, Option<String>)>,
}

impl Ids {
    /// What's known of `lib`'s clips, taken out (another library's stay).
    fn of(lib: &Path) -> Self {
        let mut all = IDS.lock().unwrap();
        let (known, rest): (BTreeMap<_, _>, BTreeMap<_, _>) = std::mem::take(&mut *all).into_iter().partition(|(path, _)| path.starts_with(lib));
        *all = rest;
        Self { known, seen: BTreeMap::new() }
    }

    /// The id of the clip at `path` (`meta`: its metadata): as read before
    /// when it's the same file, else read now.
    fn get(&mut self, path: &Path, meta: &std::fs::Metadata) -> Option<String> {
        let stamp = (meta.len(), meta.modified().ok(), meta.created().ok());
        let id = match self.known.remove(path) {
            Some((was, id)) if was == stamp => id,
            _ => crate::store::read_id(path),
        };
        self.seen.insert(path.to_path_buf(), (stamp, id.clone()));
        id
    }

    /// Kept for the next scan: the clips seen in this one (not those gone).
    fn keep(self) {
        IDS.lock().unwrap().extend(self.seen);
    }
}

/// The library's folders, by name. Hidden ones (`.requiem`, the edits)
/// aren't clips.
pub fn folders(lib: &Path) -> Vec<String> {
    entries(lib).filter_map(|e| game_folder(&e)).collect()
}

fn entries(dir: &Path) -> impl Iterator<Item = std::fs::DirEntry> {
    std::fs::read_dir(dir).into_iter().flatten().flatten()
}

fn game_folder(entry: &std::fs::DirEntry) -> Option<String> {
    if !entry.file_type().is_ok_and(|t| t.is_dir()) {
        return None;
    }
    let name = entry.file_name().into_string().ok()?;
    (!name.starts_with('.')).then_some(name)
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// When the library or one of its folders last changed: adding, removing or
/// renaming a clip in any of them changes this.
pub fn stamp(lib: &Path) -> Vec<Option<SystemTime>> {
    let mut names = folders(lib);
    names.sort();
    std::iter::once(modified(lib)).chain(names.iter().map(|n| modified(&lib.join(n)))).collect()
}

#[cfg(windows)]
pub struct LibraryPoll {
    update: std::sync::mpsc::Sender<(PathBuf, Vec<Option<SystemTime>>)>,
    changed: std::sync::mpsc::Receiver<PathBuf>,
}

#[cfg(windows)]
impl LibraryPoll {
    pub fn start(ctx: egui::Context, mut path: PathBuf, mut previous: Vec<Option<SystemTime>>) -> Self {
        use std::sync::mpsc::{self, RecvTimeoutError};
        let (update, updates) = mpsc::channel();
        let (changed, received) = mpsc::channel();
        std::thread::Builder::new().name("library changes".into()).spawn(move || {
            let mut watch = LibraryWatch::default();
            loop {
                match updates.recv_timeout(std::time::Duration::from_secs(1)) {
                    Ok((next, stamp)) => (path, previous) = (next, stamp),
                    Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => {
                        if watch.needs_check(&path) {
                            let next = stamp(&path);
                            if next != previous {
                                previous = next;
                                if changed.send(path.clone()).is_err() {
                                    break;
                                }
                                ctx.request_repaint();
                            }
                        }
                    }
                }
            }
        }).expect("spawn library watch");
        Self { update, changed: received }
    }

    pub fn watched(&self, path: &Path, stamp: &[Option<SystemTime>]) {
        let _ = self.update.send((path.to_owned(), stamp.to_vec()));
    }

    pub fn changed(&self, path: &Path) -> bool {
        self.changed.try_iter().fold(false, |found, changed| found || changed == path)
    }
}

/// Windows can tell the regular library poll that the directory tree is
/// unchanged without enumerating every file. Other systems poll the stamp.
#[cfg(windows)]
#[derive(Default)]
pub struct LibraryWatch {
    path: PathBuf,
    root_time: Option<SystemTime>,
    notification: Option<DirNotification>,
    last_check: Option<std::time::Instant>,
}

#[cfg(windows)]
impl LibraryWatch {
    pub fn needs_check(&mut self, lib: &Path) -> bool {
        let root_time = modified(lib);
        if self.path != lib || self.root_time != root_time {
            self.path = lib.to_owned();
            self.root_time = root_time;
            self.notification = root_time.and_then(|_| DirNotification::open(lib));
            self.last_check = Some(std::time::Instant::now());
            return true;
        }
        let changed = match self.notification.as_ref().and_then(DirNotification::changed) {
            Some(changed) => changed,
            None => {
                self.notification = None;
                true
            }
        };
        let now = std::time::Instant::now();
        let due = self.last_check.is_none_or(|last| now.duration_since(last) >= std::time::Duration::from_secs(30));
        if changed || due {
            self.last_check = Some(now);
        }
        changed || due
    }
}

#[cfg(windows)]
struct DirNotification(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl DirNotification {
    fn open(lib: &Path) -> Option<Self> {
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::Storage::FileSystem::{
            FILE_NOTIFY_CHANGE_ATTRIBUTES, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FindFirstChangeNotificationW,
        };
        let path: Vec<u16> = std::path::absolute(lib).ok()?.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let path = windows::core::PCWSTR(path.as_ptr());
        Self::fixed_volume(path)?;
        let flags = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_ATTRIBUTES;
        // The UTF-16 buffer is NUL-terminated and lives through the call.
        unsafe { FindFirstChangeNotificationW(path, true, flags) }.ok().map(Self)
    }

    fn fixed_volume(path: windows::core::PCWSTR) -> Option<()> {
        use std::os::windows::ffi::OsStringExt;
        use std::os::windows::io::AsRawHandle;
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetVolumeNameForVolumeMountPointW, GetVolumePathNameW};
        use windows::Win32::System::IO::DeviceIoControl;
        use windows::Win32::System::Ioctl::{IOCTL_STORAGE_GET_HOTPLUG_INFO, STORAGE_HOTPLUG_INFO};
        use windows::Win32::System::WindowsProgramming::DRIVE_FIXED;
        use windows::core::PCWSTR;

        let mut root = [0; 260];
        let mut volume = [0; 50];
        // The volume API resolves mounted folders as well as drive roots.
        unsafe {
            GetVolumePathNameW(path, &mut root).ok()?;
            let root = PCWSTR(root.as_ptr());
            if GetDriveTypeW(root) != DRIVE_FIXED {
                return None;
            }
            GetVolumeNameForVolumeMountPointW(root, &mut volume).ok()?;
        }
        // Some external SSDs report fixed media even though the device can be removed.
        let len = volume.iter().position(|&c| c == 0)?;
        let name = std::ffi::OsString::from_wide(volume.get(..len)?.strip_suffix(&[u16::from(b'\\')])?);
        let handle = std::fs::OpenOptions::new().access_mode(0).open(name).ok()?;
        let mut info = STORAGE_HOTPLUG_INFO::default();
        let mut written = 0;
        let size = size_of::<STORAGE_HOTPLUG_INFO>() as u32;
        unsafe {
            DeviceIoControl(HANDLE(handle.as_raw_handle()), IOCTL_STORAGE_GET_HOTPLUG_INFO, None, 0, Some((&mut info as *mut STORAGE_HOTPLUG_INFO).cast()), size, Some(&mut written), None).ok()?;
        }
        (written == size && !info.MediaRemovable && !info.MediaHotplug && !info.DeviceHotplug).then_some(())
    }

    fn changed(&self) -> Option<bool> {
        use windows::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
        use windows::Win32::Storage::FileSystem::FindNextChangeNotification;
        use windows::Win32::System::Threading::WaitForSingleObject;
        // Re-arm before taking the snapshot so changes during it remain visible.
        unsafe {
            match WaitForSingleObject(self.0, 0) {
                WAIT_TIMEOUT => Some(false),
                WAIT_OBJECT_0 => FindNextChangeNotification(self.0).ok().map(|()| true),
                _ => None,
            }
        }
    }
}

#[cfg(windows)]
impl Drop for DirNotification {
    fn drop(&mut self) {
        // This owns the handle. All checks on it are synchronous.
        let _ = unsafe { windows::Win32::Storage::FileSystem::FindCloseChangeNotification(self.0) };
    }
}

/// The clips directly in `dir`, which is `lib` or its `folder`.
fn scan_dir(lib: &Path, entries: impl Iterator<Item = std::fs::DirEntry>, folder: Option<&str>, any_edits: bool, ids: &mut Ids) -> Vec<Clip> {
    entries
        .filter_map(|entry| {
            let path = entry.path();
            // Recordings are written to a hidden `.clip_….mp4` and only renamed when
            // finished, so skipping dotfiles hides anything still being written.
            if path.file_name()?.to_string_lossy().starts_with('.') {
                return None;
            }
            let ext_ok = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| VIDEO_EXTS.contains(&e.to_ascii_lowercase().as_str()))
                .unwrap_or(false);
            let image = is_image(&path);
            if !ext_ok && !image {
                return None;
            }
            let meta = entry.metadata().ok()?;
            if !meta.is_file() {
                return None;
            }
            // Only videos are edited.
            let id = if any_edits && !image { ids.get(&path, &meta) } else { None };
            let original = id.as_deref().and_then(|id| crate::store::find_original(lib, id));
            let kept_bytes = id.as_deref().map_or(0, |id| dir_bytes(&crate::store::assets_dir(lib, id)));
            Some(Clip {
                name: path.file_name()?.to_string_lossy().into_owned(),
                modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                created: meta.created().ok(),
                size_bytes: meta.len(),
                id,
                original,
                folder: folder.map(str::to_owned),
                kept_bytes,
                path,
            })
        })
        .collect()
}

/// The bytes in the files directly in `dir` (0 if there's no such folder).
fn dir_bytes(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    entries.flatten().filter_map(|e| e.metadata().ok()).filter(|m| m.is_file()).map(|m| m.len()).sum()
}

/// The folder for clips with no game.
pub const DESKTOP: &str = "Desktop";

/// A folder name for a game, as Windows (the strictest) allows: "Counter-Strike:
/// Global Offensive" → "Counter-Strike Global Offensive". Names Windows keeps
/// for devices (`CON`, `COM1`…) get a `_`.
pub fn folder_name(game: &str) -> String {
    let kept: String = game.chars().filter(|&c| !c.is_control() && !FORBIDDEN.contains(&c)).collect();
    let mut name = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    // No leading dot (hidden, and how we tell our own files apart), no
    // trailing dot or space (Windows drops them).
    name = name.trim_start_matches('.').trim_end_matches(['.', ' ']).to_owned();
    if name.chars().count() > 80 {
        name = name.chars().take(80).collect::<String>().trim_end_matches(['.', ' ']).to_owned();
    }
    if name.is_empty() {
        return DESKTOP.to_owned();
    }
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit());
    if device {
        name.push('_');
    }
    name
}

/// Characters no file or folder name can have (on Windows).
const FORBIDDEN: [char; 9] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];

/// A path in `dir` for a file named `name` that isn't taken: "clip.mp4", else
/// "clip (2).mp4", "clip (3).mp4"…
pub fn free_path(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    if !path.exists() {
        return path;
    }
    let p = Path::new(name);
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| !p.exists()).expect("a free name")
}

/// Reveal a file in the OS file manager, selecting it.
pub fn reveal_in_file_manager(path: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg("-R").arg(path).spawn()?;
    }
    #[cfg(target_os = "windows")]
    {
        // `explorer /select,"<path>"` highlights the file in its folder. Passed
        // raw: Explorer doesn't understand the switch quoted as a whole, which is
        // what normal argument quoting does to a path with spaces.
        use std::os::windows::process::CommandExt;
        std::process::Command::new("explorer")
            .raw_arg(format!("/select,\"{}\"", std::path::absolute(path)?.display()))
            .spawn()?;
    }
    #[cfg(target_os = "linux")]
    {
        // The file manager's D-Bus interface opens the folder with the file
        // selected (Files, Dolphin, Nemo, …); without one, just the folder.
        if show_items(path).is_err() {
            let dir = path.parent().unwrap_or(path);
            std::process::Command::new("xdg-open").arg(dir).spawn()?;
        }
    }
    #[cfg(all(unix, not(any(target_os = "macos", target_os = "linux"))))]
    {
        let dir = path.parent().unwrap_or(path);
        std::process::Command::new("xdg-open").arg(dir).spawn()?;
    }
    Ok(())
}

/// `org.freedesktop.FileManager1.ShowItems`: show `path` selected.
#[cfg(target_os = "linux")]
fn show_items(path: &Path) -> Result<(), ashpd::zbus::Error> {
    let uri = file_uri(&std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()));
    pollster::block_on(async {
        let bus = ashpd::zbus::Connection::session().await?;
        bus.call_method(
            Some("org.freedesktop.FileManager1"),
            "/org/freedesktop/FileManager1",
            Some("org.freedesktop.FileManager1"),
            "ShowItems",
            &(vec![uri], ""),
        )
        .await
        .map(|_| ())
    })
}

/// A `file://` URI for an absolute path, with anything but plain characters
/// percent-encoded.
#[cfg(target_os = "linux")]
pub fn file_uri(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut uri = String::from("file://");
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            uri.push(b as char);
        } else {
            uri.push_str(&format!("%{b:02X}"));
        }
    }
    uri
}

/// "Today" / "Yesterday" / "Tuesday 29 September" (year added when not this year).
pub fn day_label(day: NaiveDate) -> String {
    let today = Local::now().date_naive();
    if day == today {
        "Today".to_owned()
    } else if today.pred_opt() == Some(day) {
        "Yesterday".to_owned()
    } else if day.format("%Y").to_string() == today.format("%Y").to_string() {
        day.format("%A %-d %B").to_string()
    } else {
        day.format("%A %-d %B %Y").to_string()
    }
}

/// One of our own names, taken apart: `clip_…`, `recording_…` or
/// `screenshot_…`, its time, and what follows that.
struct OwnName<'a> {
    kind: &'static str,
    at: NaiveDateTime,
    rest: &'a str,
}

fn own_name(stem: &str) -> Option<OwnName<'_>> {
    let (kind, after) = [("clip_", ""), ("recording_", "Recording "), ("screenshot_", "Screenshot ")].into_iter().find_map(|(prefix, kind)| Some((kind, stem.strip_prefix(prefix)?)))?;
    let at = NaiveDateTime::parse_from_str(after.get(..19)?, "%Y-%m-%d_%H-%M-%S").ok()?;
    Some(OwnName { kind, at, rest: after.get(19..).unwrap_or("").trim() })
}

/// What a card calls a clip, without the seconds: those are in its tip.
pub struct CardName {
    pub text: String,
    /// It has a name of its own; else `text` is when it was captured.
    pub named: bool,
    /// Capture time carried in a named clip's file stem.
    pub time: Option<chrono::NaiveTime>,
}

/// Split the editable name at the timestamp our rename dialog leaves behind.
pub fn split_rename_time(stem: &str) -> Option<(&str, chrono::NaiveTime)> {
    let (name, time) = stem.rsplit_once(" · ")?;
    let time = time.strip_prefix("Recording ").or_else(|| time.strip_prefix("Screenshot ")).unwrap_or(time);
    ["%H.%M.%S", "%I.%M.%S %p"]
        .into_iter()
        .find_map(|format| chrono::NaiveTime::parse_from_str(time, format).ok())
        .map(|time| (name, time))
}

/// A card's name for a file stem: "Rooftop ace" for a clip with a name,
/// "14:51" for one without.
pub fn card_name(stem: &str) -> CardName {
    card_name_for_clock(stem, crate::clock::is_twelve())
}

pub fn card_name_for_clock(stem: &str, twelve: bool) -> CardName {
    let Some(OwnName { kind, at, rest }) = own_name(stem) else {
        let (text, time) = split_rename_time(stem).map_or((stem, None), |(name, time)| (name, Some(time)));
        return CardName { text: text.to_owned(), named: true, time };
    };
    if let Some(name) = rest.strip_prefix("- ") {
        return CardName { text: name.to_owned(), named: true, time: Some(at.time()) };
    }
    let time = crate::clock::hm_for_clock(&at, twelve);
    CardName { text: if rest.is_empty() { format!("{kind}{time}") } else { format!("{kind}{time} {rest}") }, named: false, time: None }
}

/// Friendly title for a file stem: "clip_2026-10-01_14-51-01" → "14:51:01"
/// (or "2:51:01 PM", see `clock`),
/// "recording_…" → "Recording 14:51:01", "screenshot_…" → "Screenshot
/// 14:51:01", and with what happened in the game ("clip_… - 3 kills on
/// Mirage") → "3 kills on Mirage · 14:51:01"; anything else (a renamed clip)
/// as is.
pub fn title_for_stem(stem: &str) -> String {
    title_for_clock(stem, crate::clock::is_twelve())
}

pub fn title_for_clock(stem: &str, twelve: bool) -> String {
    let Some(OwnName { kind, at, rest }) = own_name(stem) else { return stem.to_owned() };
    let time = crate::clock::time_for_clock(&at, twelve);
    if let Some(details) = rest.strip_prefix("- ") {
        return format!("{details} · {kind}{time}");
    }
    if rest.is_empty() { format!("{kind}{time}") } else { format!("{kind}{time} {rest}") }
}

/// A safe file name for a clip, e.g. a card title "14:51:01" → "14.51.01".
pub fn sanitize_name(name: &str) -> String {
    name.chars()
        .map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '.' } else { c })
        .collect::<String>()
        .trim()
        .trim_start_matches('.')
        .to_owned()
}

/// Check a name the user typed for a clip and turn it into a path next to
/// `existing` (same folder, same extension). `current` is the clip being renamed,
/// which may keep its own name.
pub fn path_for_name(dir: &Path, name: &str, ext: &str, current: Option<&Path>) -> Result<PathBuf, String> {
    let name = check_name(name, "Give the clip a name.")?;
    let path = dir.join(format!("{name}.{ext}"));
    if path.exists() && current != Some(path.as_path()) {
        return Err("A clip with that name already exists.".into());
    }
    Ok(path)
}

/// Check a new name the user typed for one of the library's folders, and
/// turn it into its path.
pub fn path_for_folder(lib: &Path, name: &str, current: &Path) -> Result<PathBuf, String> {
    let name = check_name(name, "Give the folder a name.")?;
    if name.ends_with('.') {
        return Err("Names can't end with a dot.".into());
    }
    let path = lib.join(name);
    // A change of case only is the same folder on Windows and macOS.
    let same = path.to_string_lossy().to_lowercase() == current.to_string_lossy().to_lowercase();
    if path.exists() && !same {
        return Err("A folder with that name already exists.".into());
    }
    Ok(path)
}

/// A name the user typed, trimmed, if a file or folder can have it.
fn check_name<'a>(name: &'a str, empty: &str) -> Result<&'a str, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(empty.into());
    }
    if name.starts_with('.') {
        return Err("Names can't start with a dot.".into());
    }
    if let Some(c) = name.chars().find(|c| FORBIDDEN.contains(c)) {
        return Err(format!("Names can't contain “{c}”."));
    }
    Ok(name)
}

/// Rename a clip. Its edit follows by id, so only the file moves.
pub fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::rename(from, to)
}

/// Open a file in the OS default application (video player).
pub fn open_in_default_app(path: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(path).spawn()?;
    }
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        use windows::core::{HSTRING, w};
        let file = HSTRING::from(std::path::absolute(path)?.as_os_str());
        // SAFETY: plain strings in, no window handle; returns a pseudo-HINSTANCE
        // that's > 32 on success.
        let result = unsafe { ShellExecuteW(None, w!("open"), &file, None, None, SW_SHOWNORMAL) };
        if result.0 as isize <= 32 {
            return Err(std::io::Error::other("no app is set up to play this file"));
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open").arg(path).spawn()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_and_names() {
        assert_eq!(title_for_stem("clip_2026-10-01_14-51-01"), "14:51:01");
        assert_eq!(title_for_stem("recording_2026-10-01_14-51-01"), "Recording 14:51:01");
        assert_eq!(title_for_stem("screenshot_2026-10-01_14-51-01 (2)"), "Screenshot 14:51:01 (2)");
        assert_eq!(title_for_stem("clip_2026-10-01_14-51-01 (edit)"), "14:51:01 (edit)");
        assert_eq!(title_for_stem("Ace clutch"), "Ace clutch");
        assert_eq!(title_for_stem("clip_2026-10-01_14-51-01 - 3 kills on Mirage"), "3 kills on Mirage · 14:51:01");
        assert_eq!(title_for_stem("recording_2026-10-01_14-51-01 - Ace on Mirage (edit)"), "Ace on Mirage (edit) · Recording 14:51:01");
        assert_eq!(sanitize_name("14:51:01 (edit)"), "14.51.01 (edit)");
    }

    #[test]
    fn card_names() {
        let name = |stem: &str| {
            let n = card_name_for_clock(stem, false);
            (n.text, n.named)
        };
        assert_eq!(name("clip_2026-10-01_14-51-01"), ("14:51".to_owned(), false));
        assert_eq!(name("clip_2026-10-01_14-51-01 (edit)"), ("14:51 (edit)".to_owned(), false));
        assert_eq!(name("screenshot_2026-10-01_14-51-01"), ("Screenshot 14:51".to_owned(), false));
        assert_eq!(name("clip_2026-10-01_14-51-01 - 3 kills on Mirage"), ("3 kills on Mirage".to_owned(), true));
        assert_eq!(name("Ace clutch"), ("Ace clutch".to_owned(), true));
        assert_eq!(name("clip_of_the_day"), ("clip_of_the_day".to_owned(), true));
        assert_eq!(name("Rooftop ace · 3.22.35 PM"), ("Rooftop ace".to_owned(), true));
        assert_eq!(name("Rooftop ace · 15.22.35"), ("Rooftop ace".to_owned(), true));
        assert_eq!(name("Rooftop ace · 25.22.35"), ("Rooftop ace · 25.22.35".to_owned(), true));
        assert_eq!(card_name("Rooftop ace · 3.22.35 PM").time, chrono::NaiveTime::from_hms_opt(15, 22, 35));
    }

    #[test]
    fn folder_names() {
        assert_eq!(folder_name("osu!"), "osu!");
        assert_eq!(folder_name("Counter-Strike: Global Offensive"), "Counter-Strike Global Offensive");
        assert_eq!(folder_name("  What?  Now... "), "What Now");
        assert_eq!(folder_name(".hack//G.U."), "hackG.U");
        assert_eq!(folder_name("CON"), "CON_");
        assert_eq!(folder_name("com3"), "com3_");
        assert_eq!(folder_name("Company"), "Company");
        assert_eq!(folder_name("???"), DESKTOP);
    }

    #[test]
    fn scans_game_folders() {
        let lib = std::env::temp_dir().join(format!("hc-scan-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&lib);
        std::fs::create_dir_all(lib.join("osu!")).unwrap();
        std::fs::create_dir_all(lib.join(".requiem").join("abcdef12")).unwrap();
        std::fs::write(lib.join("clip_2026-10-01_14-51-01.mp4"), b"x").unwrap();
        std::fs::write(lib.join("osu!").join("clip_2026-10-02_14-51-01.mp4"), b"x").unwrap();
        std::fs::write(lib.join("osu!").join(".clip_2026-10-02_14-52-01.mp4"), b"x").unwrap();
        std::fs::write(lib.join("osu!").join("screenshot_2026-10-02_14-53-01.png"), b"x").unwrap();
        std::fs::write(lib.join("osu!").join(".screenshot_2026-10-02_14-54-01.png"), b"x").unwrap();
        std::fs::write(lib.join("notes.txt"), b"x").unwrap();
        std::fs::write(lib.join(".requiem").join("abcdef12").join("original.mp4"), b"x").unwrap();
        let found: Vec<(String, Option<String>)> = scan(&lib).into_iter().map(|c| (c.name, c.folder)).collect();
        assert_eq!(
            found,
            [
                ("screenshot_2026-10-02_14-53-01.png".to_owned(), Some("osu!".to_owned())),
                ("clip_2026-10-02_14-51-01.mp4".to_owned(), Some("osu!".to_owned())),
                ("clip_2026-10-01_14-51-01.mp4".to_owned(), None)
            ]
        );
        assert_eq!(free_path(&lib, "clip_2026-10-01_14-51-01.mp4"), lib.join("clip_2026-10-01_14-51-01 (2).mp4"));
        assert_eq!(free_path(&lib, "new.mp4"), lib.join("new.mp4"));
        assert!(path_for_folder(&lib, "OSU!", &lib.join("osu!")).is_ok());
        assert!(path_for_folder(&lib, "osu!", &lib.join("Desktop")).is_err());
        std::fs::remove_dir_all(&lib).unwrap();
    }

    /// An MP4 holding just its comment (QuickTime's way): `moov/udta/©cmt`.
    fn mp4_with_comment(text: &str) -> Vec<u8> {
        let boxed = |kind: &[u8; 4], body: &[u8]| [&((body.len() + 8) as u32).to_be_bytes()[..], kind, body].concat();
        let cmt = [&(text.len() as u16).to_be_bytes()[..], &[0, 0], text.as_bytes()].concat();
        boxed(b"moov", &boxed(b"udta", &boxed(b"\xa9cmt", &cmt)))
    }

    /// A clip's id is read from its file once: a scan reads it again only
    /// when the file has changed (its size, or when it was modified or made).
    #[test]
    fn ids_are_read_again_only_from_changed_files() {
        let lib = std::env::temp_dir().join(format!("hc-ids-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&lib);
        std::fs::create_dir_all(lib.join(crate::store::DIR)).unwrap();
        let clip = lib.join("clip_2026-10-01_14-51-01.mp4");
        let id = || scan(&lib).into_iter().find(|c| c.path == clip).and_then(|c| c.id);
        std::fs::write(&clip, mp4_with_comment("requiem: id=aaaaaaaa")).unwrap();
        assert_eq!(id().as_deref(), Some("aaaaaaaa"));
        // Written over with as many bytes, and its time put back: the same
        // file as far as can be told, so not read.
        let modified = std::fs::metadata(&clip).unwrap().modified().unwrap();
        std::fs::write(&clip, mp4_with_comment("requiem: id=bbbbbbbb")).unwrap();
        std::fs::File::options().write(true).open(&clip).unwrap().set_modified(modified).unwrap();
        assert_eq!(id().as_deref(), Some("aaaaaaaa"), "read again");
        // Another size: read.
        std::fs::write(&clip, mp4_with_comment("requiem: id=cccccccccc")).unwrap();
        assert_eq!(id().as_deref(), Some("cccccccccc"));
        std::fs::remove_dir_all(&lib).unwrap();
    }

    #[test]
    fn rename_validation() {
        let dir = std::env::temp_dir().join(format!("hc-rename-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("clip_2026-10-01_14-51-01.mp4");
        std::fs::write(&a, b"x").unwrap();
        std::fs::write(dir.join("Taken.mp4"), b"y").unwrap();

        assert!(path_for_name(&dir, "  ", "mp4", Some(&a)).is_err());
        assert!(path_for_name(&dir, ".hidden", "mp4", Some(&a)).is_err());
        assert!(path_for_name(&dir, "a/b", "mp4", Some(&a)).is_err());
        assert!(path_for_name(&dir, "Taken", "mp4", Some(&a)).is_err());
        let to = path_for_name(&dir, "Ace clutch", "mp4", Some(&a)).unwrap();
        rename(&a, &to).unwrap();
        assert!(to.exists() && !a.exists());
        // Renaming to its own name is allowed.
        assert!(path_for_name(&dir, "Ace clutch", "mp4", Some(&to)).is_ok());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
