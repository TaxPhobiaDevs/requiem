//! One poll on the games thread. Window titles never leave this pass.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use capture::running::{self, Process};

use super::{Game, OpenGame, Pick, installed_game};
use crate::discord::{self, KnownGame};

/// Polls (one a second) a program stays open without its window: a game
/// that changes display mode makes a new one. Longer, it's closed to the tray.
const WINDOW_GONE: u32 = 5;

#[derive(Default)]
pub(super) struct Detector {
    scan: running::Scan,
    stores: HashMap<PathBuf, Option<String>>,
    seen: HashMap<u32, Seen>,
    history: History,
}

/// What says which game a program is, weakest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Proof {
    /// Some words of its name in the title.
    Words,
    Store,
    /// Its whole name in the title.
    Title,
}

/// A process that has had a window, for as long as it lives: titles change,
/// and windows come and go. The program is kept too, as ids are reused.
struct Seen {
    id: String,
    path: PathBuf,
    game: Option<(Proof, Game)>,
    /// Polls since it last had a window.
    gone: u32,
}

pub(super) struct Poll {
    pub open: Vec<OpenGame>,
    pub windows: HashMap<String, u32>,
    pub listed: bool,
    pub elevated: Option<String>,
    pub reason: &'static str,
}

struct Candidate {
    open: OpenGame,
    pid: u32,
    capturable: bool,
    front: bool,
    fullscreen: bool,
    audio: bool,
    area: u64,
}

impl Detector {
    pub fn poll(&mut self, apps: &[(String, String)]) -> Poll {
        let mut candidates = Vec::new();
        let listed_apps: HashMap<_, _> = apps.iter().map(|(id, name)| (id.to_ascii_lowercase(), name)).collect();
        let mut listed = false;
        let mut elevated = None;
        let processes = self.scan.poll(discord::needs_title);
        let sees_windows = self.scan.sees_windows();
        let live: HashSet<_> = processes.iter().map(|p| p.pid).collect();
        self.seen.retain(|pid, _| live.contains(pid));
        for p in processes {
            let custom = listed_apps.get(&p.id.to_ascii_lowercase()).copied();
            listed |= custom.is_some() && p.window.is_some();
            let Some(open) = self.identify(&p, discord::known_games(&p.id, &p.path), custom, sees_windows) else { continue };
            if p.foreground && capture::front_keeps_keys(p.pid) {
                elevated = Some(open.game.name.clone());
            }
            candidates.push(Candidate {
                open, pid: p.pid, front: p.foreground, audio: false,
                capturable: p.window.as_ref().is_some_and(|w| w.capturable),
                fullscreen: p.window.as_ref().is_some_and(|w| w.fullscreen),
                area: p.window.as_ref().map_or(0, |w| w.area),
            });
        }
        if candidates.len() > 1 {
            let playing: HashSet<_> = self.scan.playing().into_iter().collect();
            for c in &mut candidates {
                c.audio = playing.contains(&c.pid);
            }
        }
        let reason = self.history.rank(&mut candidates);
        let mut windows = HashMap::new();
        let mut seen = HashSet::new();
        let mut open = Vec::new();
        for c in candidates {
            if c.capturable {
                windows.entry(c.open.id.clone()).or_insert(c.pid);
            }
            if seen.insert(c.open.id.to_ascii_lowercase()) {
                open.push(c.open);
            }
        }
        Poll { open, windows, reason, listed, elevated }
    }

    /// `entries`: Discord's games of this executable. `custom`: its name on
    /// the person's list. `sees_windows`: a program without a window is known
    /// to have none.
    fn identify(&mut self, p: &Process, entries: Option<&[KnownGame]>, custom: Option<&String>, sees_windows: bool) -> Option<OpenGame> {
        let mut id = p.id.clone();
        if let Some(entries) = entries {
            if !discord::shared(entries) {
                return discord::resolve(entries, "").map(|(game, _)| OpenGame { id, game });
            }
            id = running::instance(p.pid, &p.id);
        }
        // Windows says the path only of a process with a window.
        let mut seen = self.seen.remove(&p.pid).filter(|s| s.id == p.id && (p.path.as_os_str().is_empty() || s.path == p.path));
        if let Some(w) = &p.window {
            let old = seen.and_then(|s| s.game);
            let game = match (old, self.recognize(p, entries, &w.title)) {
                // Another game's whole name corrects what was known.
                (Some(old), Some(new)) if new.0 == Proof::Title || new.0 > old.0 => Some(new),
                (Some(old), _) => Some(old),
                (None, new) => new,
            };
            seen = Some(Seen { id: p.id.clone(), path: p.path.clone(), game, gone: 0 });
        } else if let Some(s) = &mut seen {
            s.gone = s.gone.saturating_add(1);
        }
        let windowed = seen.as_ref().filter(|s| s.gone <= WINDOW_GONE);
        let game = windowed.and_then(|s| s.game.as_ref()).map(|(_, g)| g.clone()).or_else(|| {
            let name = custom.filter(|_| windowed.is_some() || !sees_windows)?;
            Some(Game { name: name.clone(), icon: None })
        });
        if let Some(s) = seen {
            self.seen.insert(p.pid, s);
        }
        game.map(|game| OpenGame { id, game })
    }

    /// The game a program with a window is, by its title or its store folder.
    fn recognize(&mut self, p: &Process, entries: Option<&[KnownGame]>, title: &str) -> Option<(Proof, Game)> {
        let words = match entries.and_then(|e| discord::resolve(e, title)) {
            Some((game, true)) => return Some((Proof::Title, game)),
            partial => partial.map(|(game, _)| (Proof::Words, game)),
        };
        // A store folder alone also identifies launchers and background
        // services.
        let store = if p.path.as_os_str().is_empty() || helper(&p.id) {
            None
        } else {
            self.stores.entry(p.path.clone()).or_insert_with(|| installed_game(&p.path)).clone()
        };
        store.map(|name| (Proof::Store, Game { name, icon: None })).or(words)
    }
}

fn helper(id: &str) -> bool {
    let exe = id.to_ascii_lowercase();
    ["launcher", "webhelper", "crashhandler", "crashreport", "crashpad", "anticheat", "anti-cheat", "battleye", "wallpaper", "unins", "redist"]
        .iter().any(|s| exe.contains(*s))
        || matches!(exe.trim_end_matches(".exe"), "steam" | "gameoverlayui" | "start_protected_game" | "beservice" | "cefsharp.browsersubprocess" | "unityhub")
}

/// Keep focus order only while those processes live. A browser, our own
/// window or the desktop leaves that order alone.
#[derive(Default)]
struct History {
    tick: u64,
    played: HashMap<u32, u64>,
    previous: Option<u32>,
}

impl History {
    fn rank(&mut self, games: &mut [Candidate]) -> &'static str {
        self.tick += 1;
        let mut played = HashMap::new();
        for c in games.iter() {
            if c.front {
                played.insert(c.pid, self.tick);
            } else if let Some(&last) = self.played.get(&c.pid) {
                played.insert(c.pid, last);
            }
        }
        self.played = played;
        games.sort_by_key(|c| Reverse((
            self.played.get(&c.pid).copied(), self.previous == Some(c.pid),
            c.fullscreen, c.audio, c.area, Reverse(c.pid),
        )));
        let reason = match games.first() {
            None => "no game open",
            Some(c) if c.front => "foreground",
            Some(c) if self.played.contains_key(&c.pid) => "last played",
            Some(c) if self.previous == Some(c.pid) => "still open",
            Some(_) if games.len() == 1 => "only game open",
            Some(c) if games[1].fullscreen != c.fullscreen => "fullscreen",
            Some(c) if games[1].audio != c.audio => "playing audio",
            Some(c) if games[1].area != c.area => "largest window",
            Some(_) => "process id tie-break",
        };
        self.previous = games.first().map(|c| c.pid);
        reason
    }
}

#[derive(Default)]
pub(super) struct Selection {
    pub open: Vec<OpenGame>,
    pub windows: HashMap<String, u32>,
    pub pick: Pick,
    pub active: Option<OpenGame>,
    aim: Option<Aim>,
}

/// The window the picked game is captured by.
struct Aim {
    id: String,
    pid: u32,
    /// Polls since it was last there.
    gone: u32,
}

impl Selection {
    pub fn select(&mut self, pick: Pick, reason: &str) {
        let chosen = match &pick {
            Pick::Game(id) => self.open.iter().find(|g| g.id == *id),
            _ => None,
        };
        let (active, why) = match &pick {
            Pick::Screen => (None, "screen selected"),
            Pick::Game(_) if chosen.is_some() => (chosen, "selected by hand"),
            _ => (self.open.first(), reason),
        };
        self.pick = if matches!(pick, Pick::Game(_)) && chosen.is_none() { Pick::Auto } else { pick };
        if self.active.as_ref() != active {
            // A user-listed app's display name can come from its window title.
            log::info!("active game: {} ({why})", active.map_or("Desktop", |g| g.id.as_str()));
            self.active = active.cloned();
        }
        self.take_aim();
    }

    /// Follow the picked game's window. One that's gone is waited for a
    /// moment: a game that makes a new one would put the desktop in the clip.
    fn take_aim(&mut self) {
        let Pick::Game(id) = &self.pick else {
            self.aim = None;
            return;
        };
        self.aim = match (self.windows.get(id), self.aim.take()) {
            (Some(&pid), _) => Some(Aim { id: id.clone(), pid, gone: 0 }),
            (None, Some(aim)) if aim.id == *id && aim.gone < WINDOW_GONE => Some(Aim { gone: aim.gone + 1, ..aim }),
            _ => None,
        };
    }

    /// See `Tracker::video_pick`.
    pub fn video_pick(&self) -> Pick {
        match (&self.pick, &self.aim) {
            (Pick::Game(id), Some(aim)) => Pick::Game(running::instance(aim.pid, id)),
            (Pick::Game(_), None) => Pick::Auto,
            (pick, _) => pick.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(pid: u32, front: bool, fullscreen: bool, audio: bool, area: u64) -> Candidate {
        let open = OpenGame { id: pid.to_string(), game: Game { name: pid.to_string(), icon: None } };
        Candidate { open, pid, capturable: true, front, fullscreen, audio, area }
    }

    /// The name and id `d` gives a program with this window title (`None`: no
    /// window), of the executable that Alpha Quest and Beta Storm share.
    fn named(d: &mut Detector, exe: &str, title: Option<&str>, custom: Option<&str>) -> Option<(String, String)> {
        let window = title.map(|t| running::Window { area: 0, fullscreen: false, capturable: true, title: t.into() });
        // As on Windows: no path without a window.
        let path = if window.is_some() { PathBuf::from(format!("games/{exe}")) } else { PathBuf::new() };
        let p = Process { pid: 7, id: exe.into(), path, foreground: false, window };
        let entries = discord::sharing(&["Alpha Quest", "Beta Storm"]);
        d.identify(&p, Some(&entries), custom.map(str::to_owned).as_ref(), true).map(|g| (g.game.name, g.id))
    }

    fn in_store(exe: &str) -> Detector {
        let mut d = Detector::default();
        d.stores.insert(format!("games/{exe}").into(), Some("Stored".into()));
        d
    }

    #[test]
    fn shared_in_store() {
        let name = |title: &str| named(&mut in_store("game.exe"), "game.exe", Some(title), None);
        assert_eq!(name("Loading"), Some(("Stored".into(), "pid:7:game.exe".into())));
        assert_eq!(name("Alpha").unwrap().0, "Stored");
        assert_eq!(name("Alpha Quest 1.2").unwrap().0, "Alpha Quest");
        assert_eq!(named(&mut in_store("launcher.exe"), "launcher.exe", Some("Loading"), None), None);
    }

    #[test]
    fn listed_java() {
        let mut d = Detector::default();
        let listed = Some(("My game".into(), "pid:7:javaw.exe".into()));
        assert_eq!(named(&mut d, "javaw.exe", None, Some("My game")), None);
        assert_eq!(named(&mut d, "javaw.exe", Some("Loading"), Some("My game")), listed);
        // A moment without its window, then closed to the tray.
        for _ in 0..WINDOW_GONE {
            assert_eq!(named(&mut d, "javaw.exe", None, Some("My game")), listed);
        }
        assert_eq!(named(&mut d, "javaw.exe", None, Some("My game")), None);
    }

    #[test]
    fn known_while_cloaked() {
        let mut d = Detector::default();
        let mut name = |title| named(&mut d, "game.exe", title, None).map(|g| g.0);
        assert_eq!(name(Some("Alpha Quest")).as_deref(), Some("Alpha Quest"));
        // On another desktop, whatever its title says there.
        for _ in 0..WINDOW_GONE * 2 {
            assert_eq!(name(Some("")).as_deref(), Some("Alpha Quest"));
        }
        assert_eq!(name(None).as_deref(), Some("Alpha Quest"));
        assert_eq!(name(Some("Storm")).as_deref(), Some("Alpha Quest"));
        assert_eq!(name(Some("Beta Storm")).as_deref(), Some("Beta Storm"));
    }

    #[test]
    fn rank_signals() {
        let mut games = [
            game(5, false, false, false, 10),
            game(4, false, false, false, 20),
            game(3, false, false, true, 5),
            game(2, false, true, false, 5),
            game(1, true, false, false, 0),
        ];
        History::default().rank(&mut games);
        assert_eq!(games.map(|g| g.pid), [1, 2, 3, 4, 5]);
    }

    #[test]
    fn last_played() {
        let mut history = History::default();
        let mut poll = |front: u32, count: u32| {
            let mut games: Vec<_> = (1..=count).map(|p| game(p, p == front, p == 1, p == 1, 10)).collect();
            history.rank(&mut games);
            games.first().map(|g| g.pid)
        };
        assert_eq!(poll(1, 2), Some(1));
        assert_eq!(poll(2, 2), Some(2));
        // A browser has focus, then game 2 closes, then game 1.
        assert_eq!(poll(3, 2), Some(2));
        assert_eq!(poll(3, 1), Some(1));
        assert_eq!(poll(3, 0), None);
    }

    #[test]
    fn pick_expires() {
        let open = vec![game(1, true, false, false, 0).open, game(2, false, false, false, 0).open];
        let mut s = Selection { open, ..Default::default() };
        s.select(Pick::Auto, "foreground");
        assert_eq!(s.active.as_ref(), s.open.first());
        s.select(Pick::Screen, "");
        assert_eq!(s.active, None);
        s.select(Pick::Game("2".into()), "");
        assert_eq!(s.active.as_ref(), s.open.last());
        s.open.pop();
        s.select(s.pick.clone(), "foreground");
        assert_eq!(s.pick, Pick::Auto);
        assert_eq!(s.active.as_ref(), s.open.first());
    }

    #[test]
    fn pick_without_window() {
        let picked = Pick::Game("1".into());
        let mut s = Selection { open: vec![game(1, true, false, false, 0).open], ..Default::default() };
        s.select(picked.clone(), "");
        assert_eq!((&s.pick, s.active.as_ref()), (&picked, s.open.first()), "clips go under it");
        assert_eq!(s.video_pick(), Pick::Auto, "with Sources' picture");
        s.windows.insert("1".into(), 7);
        s.select(picked.clone(), "");
        let aimed = Pick::Game(running::instance(7, "1"));
        assert_eq!(s.video_pick(), aimed);
        // A new window on its way, then none.
        s.windows.clear();
        for _ in 0..WINDOW_GONE {
            s.select(picked.clone(), "");
            assert_eq!(s.video_pick(), aimed);
        }
        s.select(picked, "");
        assert_eq!(s.video_pick(), Pick::Auto);
    }
}
