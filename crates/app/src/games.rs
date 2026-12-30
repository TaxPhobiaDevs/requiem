//! The games thread checks running programs once a second, even while the
//! app draws no frames. Discord identifies games by executable and, for
//! shared programs, window title. Store folders and listed apps fill gaps.
//!
//! The last game played stays active behind a browser or the desktop until
//! it closes. A session pick can override it. Clips and recordings go under
//! the game active longest during each, or Desktop without a game. Whole
//! sessions still follow open windows on the person's list (sessions.rs).

mod detection;

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::discord::Game;

/// Clipping and recording can run at once, each with its own history.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Capturing {
    /// Clipping: clips are of the last this many seconds.
    pub buffer: Option<u32>,
    pub record: bool,
}

/// The top bar choice for this session only.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Pick {
    #[default]
    Auto,
    Game(String),
    Screen,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OpenGame {
    /// Pass this back to Pick::Game. Shared programs include the process id.
    pub id: String,
    pub game: Game,
}

#[derive(Default)]
struct State {
    selection: detection::Selection,
    capturing: Capturing,
    /// The games and apps list: (id, name).
    apps: Vec<(String, String)>,
    /// Active game each second, newest last. None means Desktop.
    recent: VecDeque<Option<String>>,
    /// A recording: seconds active per game.
    totals: HashMap<Option<String>, u32>,
    /// When the recording started.
    started: Option<std::time::Instant>,
    /// A recording: the moments marked in it.
    marks: Vec<std::time::Instant>,
    /// Whether to look if a game on the list is open.
    watching: bool,
    /// A game on the list was open at the last look.
    listed_open: bool,
    /// The game in front keeps its keys from Requiem (it runs as
    /// administrator and Requiem doesn't), as the last look found.
    keeps_keys: Option<String>,
    /// Such games, to be told about once Requiem's window is looked at.
    keeping_keys: Vec<String>,
    /// The games already told about, once each a session.
    told_keeps_keys: Vec<String>,
}

/// What happened in the game in a clip, as it's saved.
#[derive(Debug, Clone, Default)]
pub struct Details {
    /// For its name: "3 kills on Mirage".
    pub summary: Option<String>,
    /// Each kill: how long before the clip's end, and what it was.
    pub moments: Vec<(Duration, String)>,
    /// A recording's marks: how long before its end each was.
    pub marks: Vec<Duration>,
}

/// Told the active game's id when it changes, on the games thread.
type OnChange = Box<dyn Fn(Option<&str>) + Send>;

/// The games thread's latest snapshot and capture history.
#[derive(Clone)]
pub struct Tracker {
    state: Arc<Mutex<State>>,
    on_change: Arc<Mutex<Option<OnChange>>>,
    /// What happens in the games that report it, for clip names.
    pub events: crate::game_events::Events,
}

impl Tracker {
    pub fn new(ctx: egui::Context) -> Self {
        let state: Arc<Mutex<State>> = Default::default();
        let tracker = Self { state, on_change: Default::default(), events: crate::game_events::Events::new() };
        let t = tracker.clone();
        std::thread::Builder::new()
            .name("games".into())
            .spawn(move || {
                let mut detector = detection::Detector::default();
                let mut was = None;
                loop {
                    let start = std::time::Instant::now();
                    let apps = t.state.lock().unwrap().apps.clone();
                    let poll = detector.poll(&apps);
                    if sample(&t, poll) {
                        ctx.request_repaint();
                    }
                    let active = t.active().map(|g| g.id);
                    if active != was {
                        if let Some(on_change) = t.on_change.lock().unwrap().as_ref() {
                            on_change(active.as_deref());
                        }
                        was = active;
                        ctx.request_repaint();
                    }
                    std::thread::sleep(Duration::from_secs(1).saturating_sub(start.elapsed()));
                }
            })
            .expect("spawn games thread");
        tracker
    }

    /// Keep up with the capture and the games and apps list (cheap when
    /// nothing changed). Clipping or a recording that starts starts a new
    /// history of its own.
    pub fn set(&self, capturing: Capturing, apps: &[(String, String)]) {
        let mut s = self.state.lock().unwrap();
        if s.capturing != capturing {
            if capturing.buffer.is_none() || s.capturing.buffer.is_none() {
                s.recent.clear();
            }
            if capturing.record != s.capturing.record {
                s.totals.clear();
                s.marks.clear();
                s.started = capturing.record.then(std::time::Instant::now);
            }
            s.capturing = capturing;
        }
        if s.apps != apps {
            s.apps = apps.to_vec();
        }
    }

    /// Call `f` with the active game's id each time it changes, on the games
    /// thread.
    pub fn on_change(&self, f: impl Fn(Option<&str>) + Send + 'static) {
        *self.on_change.lock().unwrap() = Some(Box::new(f));
    }

    pub fn active(&self) -> Option<OpenGame> {
        self.state.lock().unwrap().selection.active.clone()
    }

    pub fn open_games(&self) -> Vec<OpenGame> {
        self.state.lock().unwrap().selection.open.clone()
    }

    pub fn pick(&self) -> Pick {
        self.state.lock().unwrap().selection.pick.clone()
    }

    /// Process-only detection can find games the desktop can't show us.
    pub fn can_capture_game(&self, id: &str) -> bool {
        self.state.lock().unwrap().selection.windows.contains_key(id)
    }

    /// What the pick makes of the picture: a game by the process that owns
    /// its window, or Auto (what Sources says) for one without a window to
    /// capture, whose picture would be empty.
    pub fn video_pick(&self) -> Pick {
        self.state.lock().unwrap().selection.video_pick()
    }

    pub fn set_pick(&self, pick: Pick) {
        self.state.lock().unwrap().selection.select(pick, "automatic selection resumed");
    }

    /// The game active longest during the requested part of the buffer.
    pub fn clip_game(&self, secs: Option<u32>) -> Option<String> {
        let s = self.state.lock().unwrap();
        if s.recent.is_empty() {
            return s.selection.active.as_ref().map(|g| g.game.name.clone());
        }
        let mut counts: HashMap<&Option<String>, u32> = HashMap::new();
        for g in s.recent.iter().rev().take(secs.map_or(usize::MAX, |n| n as usize)) {
            *counts.entry(g).or_default() += 1;
        }
        longest(counts.into_iter().map(|(g, n)| (g.clone(), n)))
    }

    /// What happened in the game in a replay clip saved now ("3 kills on
    /// Mirage", and when each kill was), if the game reports it.
    pub fn clip_details(&self, requested: Option<u32>) -> Details {
        let Some(buffer) = self.state.lock().unwrap().capturing.buffer else { return Details::default() };
        let secs = requested.unwrap_or(buffer).min(buffer);
        let now = std::time::Instant::now();
        let Some(since) = now.checked_sub(Duration::from_secs(secs.into())) else { return Details::default() };
        Details { summary: self.events.summary(since), moments: self.events.moments(since, now), marks: Vec::new() }
    }

    /// What happened in the game during the recording that's being stopped,
    /// and the moments marked in it.
    pub fn recording_details(&self) -> Details {
        let s = self.state.lock().unwrap();
        let Some(started) = s.started else { return Details::default() };
        let now = std::time::Instant::now();
        let marks = s.marks.iter().map(|at| now.saturating_duration_since(*at)).collect();
        drop(s);
        Details { summary: self.events.summary(started), moments: self.events.moments(started, now), marks }
    }

    /// Mark this moment in the recording, if one runs. Whether it did.
    pub fn mark(&self) -> bool {
        let mut s = self.state.lock().unwrap();
        if !s.capturing.record {
            return false;
        }
        s.marks.push(std::time::Instant::now());
        true
    }

    /// Look whether a game on the list is open, or stop looking.
    pub fn watch(&self, on: bool) {
        let mut s = self.state.lock().unwrap();
        s.watching = on;
        if !on {
            s.listed_open = false;
        }
    }

    /// A game on the list was open at the last look (while watching).
    pub fn listed_open(&self) -> bool {
        self.state.lock().unwrap().listed_open
    }

    /// A game that kept Requiem's shortcuts from it while in front (it runs
    /// as administrator and Requiem doesn't), not told about before: once
    /// each a session.
    pub fn take_keeping_keys(&self) -> Option<String> {
        let mut s = self.state.lock().unwrap();
        let game = s.keeping_keys.pop()?;
        s.keeping_keys.clear();
        Some(game)
    }

    /// The game active longest during this recording.
    pub fn recording_game(&self) -> Option<String> {
        let s = self.state.lock().unwrap();
        if s.totals.is_empty() {
            return s.selection.active.as_ref().map(|g| g.game.name.clone());
        }
        longest(s.totals.iter().map(|(g, n)| (g.clone(), *n)))
    }
}

/// The game with the most seconds (a game over the desktop on a tie, then
/// by name, so the pick doesn't wobble).
fn longest(counts: impl Iterator<Item = (Option<String>, u32)>) -> Option<String> {
    counts.max_by(|(a, n), (b, m)| n.cmp(m).then(a.is_some().cmp(&b.is_some())).then(b.cmp(a))).and_then(|(g, _)| g)
}

fn sample(tracker: &Tracker, poll: detection::Poll) -> bool {
    let mut s = tracker.state.lock().unwrap();
    let warnings = s.keeping_keys.len();
    let games_changed = s.selection.open != poll.open;
    s.listed_open = s.watching && poll.listed;
    keys_kept(&mut s, poll.elevated);
    let selection = &mut s.selection;
    selection.open = poll.open;
    selection.windows = poll.windows;
    selection.select(selection.pick.clone(), poll.reason);
    let game = selection.active.as_ref().map(|g| g.game.name.clone());
    if let Some(secs) = s.capturing.buffer {
        s.recent.push_back(game.clone());
        while s.recent.len() > secs.max(1) as usize {
            s.recent.pop_front();
        }
    }
    if s.capturing.record {
        *s.totals.entry(game).or_default() += 1;
    }
    games_changed || warnings != s.keeping_keys.len()
}

/// Note a game in front that keeps keys from Requiem: no shortcut can be
/// heard while it's there (Windows keeps a program that runs as
/// administrator from the ones that don't), so it's said in the log and,
/// once, to the person.
fn keys_kept(s: &mut State, game: Option<String>) {
    if s.keeps_keys == game {
        return;
    }
    match &game {
        Some(g) => {
            log::warn!("shortcuts: the game in front runs as administrator: Windows keeps every key from Requiem until it isn't (Run as administrator in Settings)");
            if !s.told_keeps_keys.contains(g) {
                s.told_keeps_keys.push(g.clone());
                s.keeping_keys.push(g.clone());
            }
        }
        None => log::info!("shortcuts: the game that runs as administrator isn't in front any more: shortcuts reach Requiem again"),
    }
    s.keeps_keys = game;
}

/// Where a clip goes: the folder of its game (`None`: Desktop) in the
/// library, or a folder it's been renamed to (`renamed`), or the library
/// itself without folders per game.
pub fn folder_for(lib: &Path, per_game: bool, renamed: &std::collections::BTreeMap<String, String>, game: Option<&str>) -> PathBuf {
    if !per_game {
        return lib.to_path_buf();
    }
    let folder = crate::clips::folder_name(game.unwrap_or(crate::clips::DESKTOP));
    lib.join(renamed.get(&folder).cloned().unwrap_or(folder))
}

/// A game, by where it's installed: in a Steam library (named as Steam does),
/// an Epic game (as the Epic launcher does), or in GOG's or the Xbox app's
/// games folder (by its folder).
pub fn installed_game(exe: &Path) -> Option<String> {
    let parts: Vec<String> = exe.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    let after = |a: &str, b: Option<&str>| -> Option<usize> {
        (0..parts.len()).find(|&i| parts[i].eq_ignore_ascii_case(a) && b.is_none_or(|b| parts.get(i + 1).is_some_and(|p| p.eq_ignore_ascii_case(b))))
            .map(|i| i + if b.is_some() { 2 } else { 1 })
    };
    // The game's folder must hold the app, not be it.
    let folder = |i: usize| (i + 1 < parts.len()).then(|| parts[i].clone());
    if let Some((_, dir)) = capture::stores::steam_dir(exe) {
        return Some(capture::stores::steam_game(exe).map(|g| g.name).unwrap_or(dir));
    }
    if let Some(game) = capture::stores::epic_game(exe) {
        return Some(game.name);
    }
    if let Some(i) = after("GOG Galaxy", Some("Games")).or_else(|| after("GOG Games", None)) {
        return folder(i);
    }
    if let Some(i) = after("XboxGames", None) {
        return folder(i);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn games_by_folder() {
        let steam = std::env::temp_dir().join(format!("hc-steam-{}", std::process::id())).join("steamapps");
        std::fs::create_dir_all(steam.join("common")).unwrap();
        std::fs::write(
            steam.join("appmanifest_730.acf"),
            "\"AppState\"\n{\n\t\"appid\"\t\t\"730\"\n\t\"name\"\t\t\"Counter-Strike 2\"\n\t\"installdir\"\t\t\"Counter-Strike Global Offensive\"\n\t\"UserConfig\"\n\t{\n\t\t\"name\"\t\t\"other\"\n\t}\n}\n",
        )
        .unwrap();
        let cs = steam.join("common").join("Counter-Strike Global Offensive").join("game").join("bin").join("win64").join("cs2.exe");
        assert_eq!(installed_game(&cs).as_deref(), Some("Counter-Strike 2"));
        // No manifest for it: the folder's name.
        let other = steam.join("common").join("Some Game").join("game.exe");
        assert_eq!(installed_game(&other).as_deref(), Some("Some Game"));
        // The common folder itself isn't a game.
        assert_eq!(installed_game(&steam.join("common").join("stray.exe")), None);
        std::fs::remove_dir_all(steam.parent().unwrap()).unwrap();

    }

    /// Windows paths: they only parse as such on Windows.
    #[cfg(windows)]
    #[test]
    fn games_by_store_folder() {
        assert_eq!(installed_game(Path::new(r"C:\Program Files (x86)\GOG Galaxy\Games\Cyberpunk 2077\bin\x64\Cyberpunk2077.exe")).as_deref(), Some("Cyberpunk 2077"));
        assert_eq!(installed_game(Path::new(r"D:\XboxGames\Halo Infinite\Content\HaloInfinite.exe")).as_deref(), Some("Halo Infinite"));
        assert_eq!(installed_game(Path::new(r"C:\Windows\explorer.exe")), None);
        assert_eq!(installed_game(Path::new(r"C:\Program Files\Google\Chrome\Application\chrome.exe")), None);
    }

    #[test]
    fn longest_active() {
        let g = |s: &str| Some(s.to_owned());
        assert_eq!(longest([(g("CS"), 20), (None, 40)].into_iter()), None);
        assert_eq!(longest([(g("CS"), 40), (None, 20)].into_iter()), g("CS"));
        // A tie goes to the game.
        assert_eq!(longest([(g("CS"), 30), (None, 30)].into_iter()), g("CS"));
        assert_eq!(longest(std::iter::empty()), None);
    }
}
