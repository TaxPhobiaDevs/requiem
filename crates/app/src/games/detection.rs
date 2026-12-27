//! One poll on the games thread. Window titles never leave this pass.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use capture::running::{self, Process};

use super::{Game, OpenGame, Pick, installed_game};
use crate::discord;

#[derive(Default)]
pub(super) struct Detector {
    scan: running::Scan,
    stores: HashMap<PathBuf, Option<String>>,
    history: History,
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
        for p in self.scan.poll(discord::needs_title) {
            let custom = listed_apps.get(&p.id.to_ascii_lowercase()).copied();
            listed |= custom.is_some() && p.window.is_some();
            let Some(open) = self.identify(&p, custom) else { continue };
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

    fn identify(&mut self, p: &Process, custom: Option<&String>) -> Option<OpenGame> {
        if let Some(entries) = discord::known_games(&p.id, &p.path) {
            let title = p.window.as_ref().map_or("", |w| w.title.as_str());
            let game = discord::resolve(entries, title)?;
            let id = if discord::shared(entries) { running::instance(p.pid, &p.id) } else { p.id.clone() };
            return Some(OpenGame { id, game });
        }
        // A store folder alone also identifies launchers and background
        // services. An explicit app remains eligible on process-only desktops.
        let store = if p.window.is_some() && !p.path.as_os_str().is_empty() && !helper(&p.id) {
            self.stores.entry(p.path.clone()).or_insert_with(|| installed_game(&p.path)).clone()
        } else {
            None
        };
        let name = store.or_else(|| custom.cloned())?;
        Some(OpenGame { id: p.id.clone(), game: Game { name, icon: None } })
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(pid: u32, front: bool, fullscreen: bool, audio: bool, area: u64) -> Candidate {
        let open = OpenGame { id: pid.to_string(), game: Game { name: pid.to_string(), icon: None } };
        Candidate { open, pid, capturable: true, front, fullscreen, audio, area }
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
}
