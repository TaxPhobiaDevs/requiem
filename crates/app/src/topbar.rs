//! The bar across the top of the window, in place of the system's title bar,
//! on every page (only the player in fullscreen goes without). One frame
//! with the rail: the page sits in the two of them.
//!
//! Left to right:
//! - **The mark**, over the rail. Its arc takes the colour of what runs.
//! - **The game now**: its icon and name, and what's happening. A click
//!   chooses another, or the screen, or leaves it to Requiem (`games.rs`).
//! - What the capture or an update has to say, when there's something.
//! - **The recorder**: a stop for each thing that runs, Record, the one
//!   thing you'd do now (Save clip while clipping), and the rest under its ∨.
//! - **The window's buttons**, where the system doesn't draw its own
//!   (macOS keeps its traffic lights, over the rail).
//!
//! While something's captured, the game's own colour lies along the bar
//! behind it, and widens for a moment as a clip is saved. At rest nothing
//! here asks for a frame.
//!
//! The empty parts drag the window. On Windows the system does that itself,
//! told what's where by [`Zones`] (`window_frame.rs`); elsewhere egui asks
//! for it, and on Linux for resizing at the window's edges too.

use std::time::{Duration, Instant};

use capture::Mode;
use egui::{Align2, Color32, FontId, Id, Pos2, Rect, Sense, Stroke, pos2, vec2};

use crate::games::{OpenGame, Pick};
use crate::nav::{Exit, Place};
use crate::settings::ShortcutAction as A;
use crate::settings_ui::Pane;
use crate::shell::{RAIL_W, link_words, reach};
use crate::theme::{self, W, icon};
use crate::ui_kit::{self, Btn, CONTROL_H, Item, Kind};
use crate::{App, Page, thumbs};

/// The bar's height: a title bar with controls in it on Windows 11; on macOS
/// what its unified toolbar takes, which centres the traffic lights
/// (`shell::centre_window_buttons`).
pub const H: f32 = if cfg!(target_os = "macos") { 52.0 } else { 48.0 };

/// Whether the window's buttons are ours to draw.
const OWN_BUTTONS: bool = !cfg!(target_os = "macos");
/// A window button's width: Windows 11's.
const BUTTON_W: f32 = 46.0;
/// The mark's side.
const MARK: f32 = 24.0;
/// The middle of the mark: over the rail's icons, or clear of the traffic
/// lights that sit there.
const MARK_X: f32 = if OWN_BUTTONS { RAIL_W / 2.0 } else { RAIL_W + 12.0 + MARK / 2.0 };
/// Where the game's block starts: its icon is in line with the page's title.
const GAME_X: f32 = if OWN_BUTTONS { RAIL_W + 14.0 } else { RAIL_W + 44.0 };
const GAME_H: f32 = 36.0;
const GAME_PAD: f32 = 10.0;
const ICON: f32 = 22.0;
/// The game's block without its words, and what words add beside themselves.
const GAME_BARE: f32 = GAME_PAD + ICON + 8.0 + 8.0 + GAME_PAD;
const GAME_WORDS: f32 = 12.0;
/// The recorder's box round its controls.
const PILL_H: f32 = 34.0;
const MORE_W: f32 = 26.0;
/// A stop in it, with the gap after it; Record too, once it's only its icon.
const SQUARE: f32 = CONTROL_H + 2.0;
/// The line between the stops and Record while neither has words: two
/// small signs side by side, one starting and the others ending something.
const DIVIDER: f32 = 5.0;
/// Between the recorder and what's beside it.
const GAP: f32 = 8.0;

// --- What gives way when the window's narrow ---

/// The words of the game's block shorten to this before the recorder's do.
const NAME_KEEP: f32 = 96.0;
/// Under this, words say nothing: only the icon is left.
const NAME_LEAST: f32 = 36.0;

/// The widths of what's in the bar, in points.
#[derive(Clone, Copy, Debug)]
struct Needs {
    /// What never goes: the mark, the game's icon, the recorder with Save
    /// clip in words and the rest as icons, and the window's buttons.
    fixed: f32,
    /// What the capture has to say, in short.
    notes: f32,
    /// What the shortcut hints, and those notes in full, add.
    hints: f32,
    /// What the recorder's other words add.
    labels: f32,
    /// The game's words.
    name: f32,
}

/// What of it is shown.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Fit {
    hints: bool,
    labels: bool,
    notes: bool,
    name: f32,
}

/// What fits in `room`. First the hints go, then the game's words shorten,
/// then the recorder's become icons; at last the game's words go, and the
/// notes.
fn fit(room: f32, n: Needs) -> Fit {
    let spare = room - n.fixed - n.notes;
    if spare >= n.labels + n.name + n.hints {
        return Fit { hints: true, labels: true, notes: true, name: n.name };
    }
    if spare - n.labels >= n.name.min(NAME_KEEP) {
        return Fit { hints: false, labels: true, notes: true, name: n.name.min(spare - n.labels) };
    }
    let notes = spare >= 0.0;
    let spare = if notes { spare } else { room - n.fixed };
    let name = if spare >= NAME_LEAST { n.name.min(spare) } else { 0.0 };
    Fit { hints: false, labels: false, notes, name }
}

// --- What's under the pointer (Windows asks) ---

/// What the bar has at a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Hit {
    /// Ours: a control, or the page.
    Client,
    /// The window is dragged by it.
    Caption,
    Maximize,
    /// The window's top edge and corners, which resize it.
    Top,
    TopLeft,
    TopRight,
}

/// Where the bar's parts are, in the window's pixels.
#[derive(Clone, Debug)]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct Zones {
    pub width: f32,
    /// The bar's height: 0 without one.
    pub bar: f32,
    /// The window's buttons, all three, and the maximise one of them.
    pub buttons: Rect,
    pub maximize: Rect,
    /// What takes clicks: the controls, and the menus and dialogs that
    /// reach over the bar.
    pub solid: Vec<Rect>,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Zones {
    pub const NONE: Self = Self { width: 0.0, bar: 0.0, buttons: Rect::NOTHING, maximize: Rect::NOTHING, solid: Vec::new() };

    /// What's at `at`. `grip`: how thick the edges that resize the window
    /// are, where they do (not maximised, nor in fullscreen).
    pub fn hit(&self, at: Pos2, grip: Option<f32>) -> Hit {
        if let Some(grip) = grip {
            // Thinner over the window's buttons, which reach the edge.
            let reach = if self.buttons.x_range().contains(at.x) { grip / 2.0 } else { grip };
            if at.y < reach {
                return if at.x < 2.0 * grip {
                    Hit::TopLeft
                } else if at.x >= self.width - 2.0 * grip {
                    Hit::TopRight
                } else {
                    Hit::Top
                };
            }
        }
        if at.y >= self.bar || self.solid.iter().any(|r| r.contains(at)) {
            Hit::Client
        } else if self.maximize.contains(at) {
            Hit::Maximize
        } else {
            Hit::Caption
        }
    }
}

// --- The mark ---

/// The mark's drawings, each for the sizes it's made for (see the files).
const MARK_24: &str = include_str!("../assets/glyph-24.svg");
const MARK_ANY: &str = include_str!("../assets/glyph.svg");

/// The mark at one size in pixels: the arc and the dot, white, to be tinted.
struct Mark {
    px: usize,
    hold: egui::TextureHandle,
    moment: egui::TextureHandle,
}

impl Mark {
    fn new(ctx: &egui::Context, px: usize) -> Self {
        let (hold, moment) = mark_shapes(px);
        let texture = |name: &str, shape: &[Pos2]| {
            let pixels = coverage(shape, px).into_iter().map(Color32::from_white_alpha).collect();
            ctx.load_texture(format!("mark-{name}-{px}"), egui::ColorImage::new([px, px], pixels), egui::TextureOptions::NEAREST)
        };
        Self { px, hold: texture("hold", &hold), moment: texture("moment", &moment) }
    }
}

/// The arc's and the dot's outlines, in pixels, for a mark `px` a side.
fn mark_shapes(px: usize) -> (Vec<Pos2>, Vec<Pos2>) {
    let size = px as f32;
    // The small drawing sits on its own pixels; the other fills all but a
    // pixel at each side (it has 4 of its 64 clear).
    let (svg, scale, from, to) = if px < 28 { (MARK_24, size / 24.0, 0.0, 0.0) } else { (MARK_ANY, (size - 2.0) / 56.0, 4.0, 1.0) };
    let place = |p: Pos2| pos2((p.x - from) * scale + to, (p.y - from) * scale + to);
    let number = |name: &str| attr(svg, "moment", name).parse::<f32>().unwrap_or(0.0);
    let (centre, r) = (pos2(number("cx"), number("cy")), number("r"));
    let dot = (0..64).map(|i| place(centre + r * egui::Vec2::angled(std::f32::consts::TAU * i as f32 / 64.0))).collect();
    (outline(attr(svg, "hold", "d")).into_iter().map(place).collect(), dot)
}

/// Attribute `name` of the element `id` in `svg`.
fn attr<'a>(svg: &'a str, id: &str, name: &str) -> &'a str {
    let of = svg.split_once(&format!("id=\"{id}\"")).map_or("", |(_, rest)| rest);
    let of = of.split_once("/>").map_or(of, |(tag, _)| tag);
    of.split_once(&format!(" {name}=\"")).and_then(|(_, rest)| rest.split_once('"')).map_or("", |(value, _)| value)
}

/// An SVG path's outline as straight lines. Only what the mark is drawn
/// with: `M`, `V`, `H`, `C` and `Z`, all absolute.
fn outline(d: &str) -> Vec<Pos2> {
    let mut out: Vec<Pos2> = Vec::new();
    for part in d.split_inclusive(|c: char| c.is_ascii_alphabetic()).collect::<Vec<_>>().windows(2) {
        // Each piece ends with the next command's letter.
        let command = part[0].chars().last().unwrap_or('Z');
        let n: Vec<f32> = part[1].trim_end_matches(|c: char| c.is_ascii_alphabetic()).split([' ', ',']).filter_map(|n| n.parse().ok()).collect();
        let at = out.last().copied().unwrap_or(Pos2::ZERO);
        match (command, n.as_slice()) {
            ('M', &[x, y]) => out.push(pos2(x, y)),
            ('V', &[y]) => out.push(pos2(at.x, y)),
            ('H', &[x]) => out.push(pos2(x, at.y)),
            ('C', n) => {
                for c in n.chunks_exact(6) {
                    let from = out.last().copied().unwrap_or(Pos2::ZERO);
                    let curve = egui::epaint::CubicBezierShape::from_points_stroke([from, pos2(c[0], c[1]), pos2(c[2], c[3]), pos2(c[4], c[5])], false, Color32::TRANSPARENT, Stroke::NONE);
                    out.extend((1..=24).map(|i| curve.sample(i as f32 / 24.0)));
                }
            }
            _ => {}
        }
    }
    out
}

/// How much of each pixel of a square `px` a side `shape` covers.
fn coverage(shape: &[Pos2], px: usize) -> Vec<u8> {
    const ROWS: usize = 8;
    let mut sums = vec![0.0f32; px * px];
    for row in 0..px * ROWS {
        let y = (row as f32 + 0.5) / ROWS as f32;
        let mut cuts: Vec<f32> = (0..shape.len())
            .filter_map(|i| {
                let (a, b) = (shape[i], shape[(i + 1) % shape.len()]);
                ((a.y <= y) != (b.y <= y)).then(|| a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y))
            })
            .collect();
        cuts.sort_by(f32::total_cmp);
        let line = &mut sums[row / ROWS * px..][..px];
        for inside in cuts.chunks_exact(2) {
            for (x, sum) in line.iter_mut().enumerate() {
                *sum += (inside[1].min(x as f32 + 1.0) - inside[0].max(x as f32)).max(0.0);
            }
        }
    }
    sums.into_iter().map(|s| (s / ROWS as f32 * 255.0).round().min(255.0) as u8).collect()
}

/// The colour an icon is known by: its pixels' average, the most colourful
/// counting most, as bright as it goes. None for one without colour.
pub fn colour(image: &egui::ColorImage) -> Option<Color32> {
    let (mut sum, mut total) = ([0.0f32; 3], 0.0);
    for p in image.pixels.iter().filter(|p| p.a() > 200) {
        let c = [p.r(), p.g(), p.b()].map(f32::from);
        let strong = c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2]);
        let weight = strong * strong;
        for (s, c) in sum.iter_mut().zip(c) {
            *s += c * weight;
        }
        total += weight;
    }
    // A few tinted pixels don't make a colour.
    if total < image.pixels.len() as f32 * 200.0 {
        return None;
    }
    let bright = 235.0 / sum[0].max(sum[1]).max(sum[2]);
    let [r, g, b] = sum.map(|c| (c * bright) as u8);
    Some(Color32::from_rgb(r, g, b))
}

// --- The bar ---

/// What the bar remembers between frames.
#[derive(Default)]
pub struct TopBar {
    mark: Option<Mark>,
    /// How many clips were being saved, and when the last one started.
    saving: usize,
    saved_at: Option<f64>,
}

/// Something the capture has to say (`App::skipped_warning`,
/// `App::blend_status`).
pub(crate) struct Note {
    pub id: &'static str,
    pub text: String,
    pub color: Color32,
    pub tip: String,
    /// A warning: a click opens these settings.
    pub opens: Option<Pane>,
}

/// The notes, left to right, each with its width, and the update's button.
struct Notes {
    said: Vec<(Note, f32)>,
    update: Option<(Btn<'static>, f32)>,
    /// All of it, with the space round each.
    width: f32,
}

/// The recorder's box, and how far each of its stops has opened.
struct Pill {
    rect: Rect,
    stream: f32,
    /// End stream in words, in the plain stop's stead.
    end: f32,
    clip: f32,
    /// The line between them and Record.
    divider: f32,
}

/// One thing that's happening: its colour, and it in words, in a word, and
/// as short as it goes beside its dot.
struct Doing {
    color: Option<Color32>,
    words: String,
    word: &'static str,
    brief: String,
}

impl App {
    /// The whole bar, over `ui`. `full`: over the player or the editor, so
    /// in the page's colour.
    pub(crate) fn top_bar(&mut self, ui: &mut egui::Ui, full: bool) {
        let p = theme::pal(ui);
        let ctx = ui.ctx().clone();
        let bar = ui.max_rect();
        let t = theme::toggle(&ctx, Id::new("topbar_page"), full, theme::NORMAL);
        ui.painter().rect_filled(bar, 0, theme::mix(p.ground, p.base, t));
        // First, so that everything else in the bar is over it.
        drag_window_area(ui, bar, "topbar");
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;

        let doing = self.doing(p);
        let shown = self.shown_game(&ctx);
        let title = ui.painter().layout_no_wrap(shown.name.clone(), theme::font(theme::T_BODY, W::Semibold), p.text);
        let states = state_lines(ui, p, &doing);

        let right = bar.right() - if OWN_BUTTONS { 3.0 * BUTTON_W + GAP } else { 10.0 };
        let least = self.recorder_width(ui, false, false);
        let words = self.recorder_width(ui, true, false);
        let hints = self.recorder_width(ui, true, true);
        let (full_notes, short_notes) = (self.notes(ui, false), self.notes(ui, true));
        let fit = fit(
            right - bar.left(),
            Needs {
                fixed: GAME_X + GAME_BARE + 2.0 * GAP + least,
                notes: short_notes.width,
                hints: hints - words + (full_notes.width - short_notes.width).max(0.0),
                labels: words - least,
                // (To the next whole point, for a sum that rounds.)
                name: (title.size().x.max(states[0].width) + GAME_WORDS).ceil(),
            },
        );

        self.light(ui, bar, shown.colour);
        self.paint_mark(ui, bar);
        let game = self.game_block(ui, bar, &shown, &doing, &states, fit.name);
        // Left to right, as Tab goes through them.
        let pill = self.recorder_pill(ui, right, bar.center().y, fit);
        let notes = fit.notes.then(|| {
            let room = Rect::from_min_max(pos2(game.right() + GAP, bar.top()), pos2(pill.rect.left() - GAP, bar.bottom()));
            self.show_notes(ui, room, if fit.hints { full_notes } else { short_notes })
        });
        let quiet = theme::toggle(&ctx, Id::new("topbar_start_quiet"), self.start_steps_back(&ctx, full), theme::NORMAL);
        self.recorder(ui, &pill, fit, quiet);
        #[cfg(not(target_os = "macos"))]
        let maximize = window_buttons(&ctx, bar);
        #[cfg(not(windows))]
        while_a_dialog_is_open(&ctx, bar);
        #[cfg(windows)]
        {
            let buttons = Rect::from_min_max(pos2(bar.right() - 3.0 * BUTTON_W, bar.top()), bar.max);
            tell_windows(&ctx, bar, buttons, maximize, [Some(game), Some(pill.rect), notes].into_iter().flatten());
        }
        #[cfg(target_os = "linux")]
        let _ = maximize;
        #[cfg(not(windows))]
        let _ = notes;
    }

    /// What runs, streaming first (it's what others see), then recording,
    /// then clipping (how far back it reaches only when it's alone).
    fn doing(&self, p: &theme::Pal) -> Vec<Doing> {
        let state = self.rec_state;
        let since = |t: Option<Instant>| thumbs::format_duration(t.map_or(Duration::ZERO, |t| t.elapsed()));
        let mut out = Vec::new();
        if state.streaming {
            let time = since(self.stream_started);
            out.push(Doing { color: Some(p.stream), words: format!("Live {time}"), word: "Live", brief: time });
        }
        if state.recording {
            let time = since(self.rec_started);
            out.push(Doing { color: Some(p.rec), words: format!("Recording {time}"), word: "Recording", brief: time });
        }
        if state.clipping {
            let words = if out.is_empty() { format!("Clipping {}", reach(self.settings.replay_seconds)) } else { "Clipping".to_owned() };
            out.push(Doing { color: Some(p.live), words, word: "Clipping", brief: "Clipping".to_owned() });
        }
        if out.is_empty() {
            // Clipping stopped while Steam records (Pause while Steam records).
            let paused = self.steam_pause.paused();
            let (words, word) = if paused { ("Paused, Steam is recording", "Paused") } else { ("Not clipping", "Not clipping") };
            out.push(Doing { color: None, words: words.to_owned(), word, brief: word.to_owned() });
        }
        out
    }

    /// What the game's block shows: the game now, or what's there without one.
    fn shown_game(&mut self, ctx: &egui::Context) -> Shown {
        if let Some(game) = self.games.active() {
            let (icon, colour) = self.game_icon(ctx, &game);
            return Shown { name: game.game.name, icon, colour, glyph: icon::GAME_CONTROLLER };
        }
        let name = if self.games.pick() == Pick::Screen { "Screen" } else { "No game open" };
        Shown { name: name.to_owned(), icon: None, colour: None, glyph: icon::MONITOR }
    }

    /// A game's picture, Discord's or its program's own, and its colour.
    fn game_icon(&mut self, ctx: &egui::Context, game: &OpenGame) -> (Option<egui::TextureHandle>, Option<Color32>) {
        if let Some(url) = &game.game.icon
            && let Some(icon) = self.web_images.icon(ctx, url)
        {
            return (Some(icon), self.web_images.colour(url));
        }
        let app = program(&game.id);
        (self.app_icons.get(ctx, app), self.app_icons.colour(app))
    }

    /// The game's colour along the bar, from behind its icon out to the
    /// right, while something's captured; wider and brighter for a moment as
    /// a clip is saved.
    fn light(&mut self, ui: &egui::Ui, bar: Rect, colour: Option<Color32>) {
        const PULSE: f32 = 0.9;
        let p = theme::pal(ui);
        let ctx = ui.ctx();
        let now = ctx.input(|i| i.time);
        if self.saving > self.topbar.saving {
            self.topbar.saved_at = Some(now);
        }
        self.topbar.saving = self.saving;
        let mut pulse = 0.0;
        if let Some(at) = self.topbar.saved_at {
            let t = (now - at) as f32 / PULSE;
            if t < 1.0 {
                // Up at once, down slowly.
                pulse = (t * 9.0).min(1.0) * (1.0 - t) * (1.0 - t);
                ctx.request_repaint();
            } else {
                self.topbar.saved_at = None;
            }
        }
        let strength = match (self.rec_state.idle(), colour.is_some(), p.dark) {
            (true, ..) => 0.0,
            (false, true, true) => 0.16,
            (false, true, false) => 0.14,
            (false, false, _) => 0.06,
        };
        let ease = |part: &str, v: f32| theme::value(ctx, Id::new(("topbar_light", part)), v, theme::SLOW);
        let strength = ease("strength", strength);
        let c = colour.unwrap_or(p.text);
        let c = Color32::from_rgb(ease("r", c.r().into()) as u8, ease("g", c.g().into()) as u8, ease("b", c.b().into()) as u8);
        if strength <= 0.0 {
            return;
        }
        let from = bar.left() + RAIL_W;
        let peak = bar.left() + GAME_X + GAME_PAD + ICON / 2.0;
        let to = peak + 380.0 + 280.0 * pulse;
        let strength = strength * (1.0 + 1.8 * pulse);
        const STEPS: u32 = 24;
        let mut mesh = egui::Mesh::default();
        for i in 0..=STEPS {
            let x = from + (to - from) * i as f32 / STEPS as f32;
            // Out of the rail's edge, then away over the bar.
            let k = if x < peak { (x - from) / (peak - from) } else { 1.0 - (x - peak) / (to - peak) };
            let k = k * k * (3.0 - 2.0 * k);
            // It lies on the page's edge: fainter towards the top.
            mesh.colored_vertex(pos2(x, bar.top()), theme::fade(c, strength * k * 0.35));
            mesh.colored_vertex(pos2(x, bar.bottom()), theme::fade(c, strength * k));
            if i > 0 {
                let n = 2 * i;
                mesh.add_triangle(n - 2, n - 1, n);
                mesh.add_triangle(n - 1, n + 1, n);
            }
        }
        ui.painter_at(bar).add(mesh);
    }

    /// The mark, on whole pixels: the arc in the colour of what runs, the
    /// dot in the text's.
    fn paint_mark(&mut self, ui: &egui::Ui, bar: Rect) {
        let p = theme::pal(ui);
        let ppp = ui.ctx().pixels_per_point();
        let px = (MARK * ppp).round().max(1.0) as usize;
        if self.topbar.mark.as_ref().is_none_or(|m| m.px != px) {
            self.topbar.mark = Some(Mark::new(ui.ctx(), px));
        }
        let Some(mark) = &self.topbar.mark else { return };
        let state = self.rec_state;
        let on = |name: &str, on: bool| theme::toggle(ui.ctx(), Id::new(("topbar_mark", name)), on, theme::SLOW);
        let mut arc = theme::mix(p.text, p.live, on("live", state.clipping));
        arc = theme::mix(arc, p.rec, on("rec", state.recording));
        arc = theme::mix(arc, p.stream, on("stream", state.streaming));
        let side = px as f32 / ppp;
        let at = pos2(bar.left() + MARK_X, bar.center().y) - vec2(side, side) / 2.0;
        let at = pos2((at.x * ppp).round() / ppp, (at.y * ppp).round() / ppp);
        let rect = Rect::from_min_size(at, vec2(side, side));
        let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        ui.painter().image(mark.hold.id(), rect, whole, arc);
        ui.painter().image(mark.moment.id(), rect, whole, p.text);
    }

    /// The game now, and its menu. `words`: the room for its words.
    fn game_block(&mut self, ui: &mut egui::Ui, bar: Rect, shown: &Shown, doing: &[Doing], states: &[StateLine], words: f32) -> Rect {
        let p = theme::pal(ui);
        let words = theme::value(ui.ctx(), Id::new("topbar_game_w"), words, theme::NORMAL);
        let rect = Rect::from_min_size(pos2(bar.left() + GAME_X, bar.center().y - GAME_H / 2.0), vec2(GAME_BARE + words, GAME_H));
        let resp = ui.interact(rect, Id::new("topbar_game"), Sense::click());
        let open = egui::Popup::is_id_open(ui.ctx(), resp.id.with("menu"));
        let hv = theme::toggle(ui.ctx(), resp.id.with("hv"), resp.hovered() || open, theme::FAST);
        let pressed = resp.is_pointer_button_down_on();
        ui.painter().rect_filled(if pressed { rect.shrink(0.5) } else { rect }, ui_kit::CARD_RADIUS, theme::fade(p.sel, hv));
        ui_kit::focus_ring(ui, &resp, ui_kit::CARD_RADIUS);

        let cy = rect.center().y;
        let at = Rect::from_min_size(pos2(rect.left() + GAME_PAD, cy - ICON / 2.0), vec2(ICON, ICON));
        match &shown.icon {
            Some(tex) => {
                egui::Image::from_texture((tex.id(), at.size())).corner_radius(5).paint_at(ui, at);
            }
            None => {
                ui.painter().text(at.center(), Align2::CENTER_CENTER, shown.glyph, FontId::proportional(20.0), p.text2);
            }
        }
        let room = words - GAME_WORDS;
        if room > 8.0 {
            let x = at.right() + 10.0;
            let clip = ui.painter_at(Rect::from_min_max(pos2(x, rect.top()), pos2(x + room + 1.0, rect.bottom())));
            let name = clip.layout_job(ui_kit::single_line_job(&shown.name, theme::font(theme::T_BODY, W::Semibold), p.text, room));
            clip.galley(pos2(x, cy - 7.5 - name.size().y / 2.0), name, p.text);
            // The longest line that fits; the last is cut.
            if let Some(line) = states.iter().find(|s| s.width <= room).or(states.last()) {
                line.paint(&clip, pos2(x, cy + 8.0), room, p);
            }
        }
        let turn = theme::toggle(ui.ctx(), resp.id.with("turn"), open, theme::NORMAL);
        ui_kit::chevron(ui.painter(), pos2(rect.right() - GAME_PAD - 4.0, cy), 3.5, turn, theme::mix(p.text3, p.text2, hv));

        let now = doing.iter().map(|d| d.words.as_str()).collect::<Vec<_>>().join(", ");
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{}. {now}. Choose what's captured", shown.name)));
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        let resp = if open { resp } else { resp.on_hover_text(format!("{}\n{now}\n\nChoose the game, or the screen", shown.name)) };
        ui_kit::menu_popup_keys(&resp, true, 180.0, |ui| self.game_menu(ui));
        rect
    }

    /// What can be captured: whatever Requiem finds, a game that's open, or
    /// the screen. For this session only.
    fn game_menu(&mut self, ui: &mut egui::Ui) {
        let pick = self.games.pick();
        let mut chosen = None;
        let auto = "Requiem finds the game you're playing, and captures what the Sources page says";
        if Item::new("Auto").icon(icon::CROSSHAIR_SIMPLE).chosen(pick == Pick::Auto).tip(auto).show(ui).clicked() {
            chosen = Some(Pick::Auto);
        }
        ui_kit::menu_sep(ui);
        let games = self.games.open_games();
        if games.is_empty() {
            Item::new("No games open").icon(icon::GAME_CONTROLLER).enabled(false).show(ui);
        }
        for game in games {
            let (tex, _) = self.game_icon(ui.ctx(), &game);
            let this = Pick::Game(game.id.clone());
            let on = pick == this;
            let seen = self.games.can_capture_game(&game.id);
            let why = "Its window can't be captured. Clips go under this game, with the picture from the Sources page";
            let item = Item::new(short(&game.game.name)).icon(icon::GAME_CONTROLLER).image(tex.map(|t| t.id())).chosen(on);
            if item.tip_opt((!seen).then(|| why.to_owned())).show(ui).clicked() {
                chosen = Some(this);
                // Said here too: the keyboard doesn't show the tip.
                if !seen {
                    self.toast_icon(icon::INFO, "Its window can't be captured, so the picture is from Sources");
                }
            }
        }
        ui_kit::menu_sep(ui);
        if Item::new("Screen").icon(icon::MONITOR).chosen(pick == Pick::Screen).tip("The whole screen, whatever game is open").show(ui).clicked() {
            chosen = Some(Pick::Screen);
        }
        if let Some(pick) = chosen {
            self.games.set_pick(pick);
        }
    }

    /// What the capture has to say (blending, frames skipped) and a new
    /// version, measured.
    fn notes(&self, ui: &egui::Ui, short: bool) -> Notes {
        let p = theme::pal(ui);
        let said: Vec<(Note, f32)> = [self.blend_status(p, short), self.skipped_warning(p, short)]
            .into_iter()
            .flatten()
            .map(|n| {
                let w = note_words(ui, &n).size().x;
                (n, w)
            })
            .collect();
        let update = self.update_button(short).map(|b| {
            let w = b.width(ui);
            (b, w)
        });
        let width = said.iter().map(|(_, w)| NOTE_LEFT + w + NOTE_RIGHT).sum::<f32>() + update.as_ref().map_or(0.0, |(_, w)| NOTE_LEFT + w + UPDATE_RIGHT);
        Notes { said, update, width }
    }

    /// `notes` at the right of `room`. Returns where they are.
    fn show_notes(&mut self, ui: &mut egui::Ui, room: Rect, notes: Notes) -> Rect {
        let mut ui = child(ui, "notes", room, egui::Layout::left_to_right(egui::Align::Center));
        ui.set_clip_rect(room.intersect(ui.clip_rect()));
        let mut x = room.right() - notes.width;
        let place = room.with_min_x(x);
        let cy = room.center().y;
        for (note, w) in notes.said {
            x += NOTE_LEFT;
            let rect = Rect::from_min_size(pos2(x, cy - CONTROL_H / 2.0), vec2(w, CONTROL_H));
            x += w + NOTE_RIGHT;
            let resp = ui.interact(rect.expand2(vec2(4.0, 0.0)), Id::new(("topbar_note", note.id)), if note.opens.is_some() { Sense::click() } else { Sense::hover() });
            let words = note_words(&ui, &note);
            ui.painter().galley(pos2(rect.left(), cy - words.size().y / 2.0), words, note.color);
            ui_kit::focus_ring(&ui, &resp, ui_kit::RADIUS);
            let kind = if note.opens.is_some() { egui::WidgetType::Button } else { egui::WidgetType::Label };
            resp.widget_info(|| egui::WidgetInfo::labeled(kind, true, &note.text));
            let resp = resp.on_hover_text(note.tip);
            if let Some(pane) = note.opens
                && resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
            {
                self.open_settings(pane);
            }
        }
        if let Some((button, w)) = notes.update {
            let slot = Rect::from_min_size(pos2(x + NOTE_LEFT, cy - CONTROL_H / 2.0), vec2(w, CONTROL_H));
            if show_button(&mut ui, "update", slot, button) {
                self.open_whats_new(ui.ctx());
            }
        }
        place
    }
}

/// The space at a note's left, and at its right (the update's button has
/// some of its own).
const NOTE_LEFT: f32 = 8.0;
const NOTE_RIGHT: f32 = 6.0;
const UPDATE_RIGHT: f32 = 4.0;

/// A note's words, a warning's bolder.
fn note_words(ui: &egui::Ui, note: &Note) -> std::sync::Arc<egui::Galley> {
    let weight = if note.opens.is_some() { W::Semibold } else { W::Medium };
    ui.painter().layout_no_wrap(note.text.clone(), theme::font(theme::T_BODY, weight), note.color)
}

// --- The recorder ---

/// The recorder's one bright thing.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Loud {
    Clip,
    Record,
    Stream,
}

impl App {
    /// Save clip while clipping (what you'd do now), else the stop of what
    /// runs, else Start clipping.
    fn loud(&self) -> Loud {
        let s = self.rec_state;
        if s.clipping || s.idle() {
            Loud::Clip
        } else if s.recording {
            Loud::Record
        } else {
            Loud::Stream
        }
    }

    /// Whether Start clipping is a quiet button: something else is the thing
    /// to do (the stop of what runs, a clip that's open, a dialog), or the
    /// empty library has a Start clipping of its own. Save clip never is.
    fn start_steps_back(&self, ctx: &egui::Context, clip_open: bool) -> bool {
        if self.rec_state.clipping {
            return false;
        }
        let empty_library = || self.page == Page::Clips && self.clips.is_empty() && self.saving == 0 && !self.renders.iter().any(|r| r.as_new);
        self.loud() != Loud::Clip || clip_open || empty_library() || ctx.memory(|m| m.top_modal_layer().is_some())
    }

    /// Save clip, or Start clipping: always there, always in words.
    fn clip_button(&self, keys: bool) -> Btn<'static> {
        let length = crate::settings_ui::length_words(self.settings.replay_seconds);
        let (btn, hint) = if self.rec_state.clipping {
            let btn = Btn::new(Kind::Primary, if self.saving > 0 { "Saving…" } else { "Save clip" });
            // The keys that do the same: all that's kept.
            let hint = self.settings.shortcuts.whole_clip().and_then(|a| self.shortcut_keys(a));
            (btn.tip(with_keys(format!("Save the last {length}"), &hint)), hint)
        } else {
            let btn = Btn::new(Kind::Primary, "Start clipping");
            let hint = self.shortcut_keys(A::ToggleBuffer);
            let what = if self.steam_pause.paused() {
                "Steam is recording. Clip anyway: it stays on until Steam's next recording".to_owned()
            } else {
                format!("Keep the last {length} ready to save")
            };
            (btn.tip(with_keys(what, &hint)), hint)
        };
        btn.keys(hint.filter(|_| keys))
    }

    /// Record, or its stop.
    fn record_button(&self, words: bool) -> Btn<'static> {
        let on = self.rec_state.recording;
        let kind = match (on, self.loud()) {
            (false, _) => Kind::Ghost,
            (true, Loud::Record) => Kind::Stop,
            (true, _) => Kind::DangerText,
        };
        let (glyph, word, what) = if on { (egui_phosphor::fill::STOP, "Stop recording", "Stop recording and save it") } else { (egui_phosphor::fill::CIRCLE, "Record", "Record until you stop") };
        let btn = if words { Btn::new(kind, word).with_icon(glyph) } else { Btn::icon(kind, glyph).exact_width(SQUARE) };
        btn.filled().tip(with_keys(what.to_owned(), &self.shortcut_keys(A::ToggleRecord)))
    }

    /// End stream, when it's the only thing running.
    fn end_button(&self) -> Btn<'static> {
        Btn::new(Kind::Live, "End stream").with_icon(egui_phosphor::fill::STOP).filled().tip("Stop streaming, everywhere it's going")
    }

    /// How wide the recorder is once it's settled.
    fn recorder_width(&self, ui: &egui::Ui, words: bool, keys: bool) -> f32 {
        let s = self.rec_state;
        let mut w = 4.0 + MORE_W + self.clip_button(keys).width(ui) + 2.0 + self.record_button(words).width(ui) + 2.0;
        if s.clipping {
            w += SQUARE;
        }
        if !words && (s.clipping || s.streaming) {
            w += DIVIDER;
        }
        if s.streaming {
            w += 2.0 + if words && self.loud() == Loud::Stream { self.end_button().width(ui) } else { CONTROL_H };
        }
        w
    }

    /// End stream is said in words, as the recorder's one bright thing.
    fn end_in_words(&self, fit: Fit) -> bool {
        self.rec_state.streaming && fit.labels && self.loud() == Loud::Stream
    }

    /// Record and Save clip, as the recorder shows them.
    fn recorder_buttons(&self, fit: Fit) -> (Btn<'static>, Btn<'static>) {
        (self.record_button(fit.labels).id("topbar_record"), self.clip_button(fit.hints).id("topbar_clip"))
    }

    /// Where the recorder is now, its right edge at `right`, `y` its middle.
    fn recorder_pill(&self, ui: &egui::Ui, right: f32, y: f32, fit: Fit) -> Pill {
        let s = self.rec_state;
        let on = |name: &str, on: bool| theme::toggle(ui.ctx(), Id::new(("topbar_stop", name)), on, theme::NORMAL);
        let end_words = self.end_in_words(fit);
        // Each opens from nothing, so what's beside it moves with it.
        let (stream, end, clip) = (on("stream", s.streaming && !end_words), on("end", end_words), on("clip", s.clipping));
        let divider = on("divider", !fit.labels && (s.clipping || s.streaming));
        let (record_btn, clip_btn) = self.recorder_buttons(fit);
        let end_w = (self.end_button().width(ui) + 2.0) * end;
        let width = 4.0 + SQUARE * (stream + clip) + end_w + DIVIDER * divider + record_btn.width(ui) + 2.0 + clip_btn.width(ui) + 2.0 + MORE_W;
        Pill { rect: Rect::from_min_size(pos2(right - width, y - PILL_H / 2.0), vec2(width, PILL_H)), stream, end, clip, divider }
    }

    /// The recorder in `pill`: a stop for the stream and for clipping,
    /// Record, Save clip, and the ∨. `quiet`: how far Start clipping has
    /// stepped back ([`App::start_steps_back`]).
    fn recorder(&mut self, ui: &mut egui::Ui, pill: &Pill, fit: Fit, quiet: f32) {
        let p = theme::pal(ui);
        let s = self.rec_state;
        let end_words = self.end_in_words(fit);
        let &Pill { rect: pill, stream: stream_t, end: end_t, clip: clip_t, divider } = pill;
        let end = self.end_button();
        let (record, clip) = self.recorder_buttons(fit);
        let clip = clip.quieted(quiet);
        let (end_w, record_w, clip_w) = ((end.width(ui) + 2.0) * end_t, record.width(ui), clip.width(ui));
        if p.dark {
            ui.painter().rect_filled(pill, ui_kit::CARD_RADIUS, p.control);
        } else {
            // On the bar's grey a grey box is lost: a lighter one, with an edge.
            ui.painter().rect(pill, ui_kit::CARD_RADIUS, theme::fade(Color32::WHITE, 0.6), Stroke::new(1.0, p.line), egui::StrokeKind::Inside);
        }

        let mut x = pill.left() + 2.0;
        let mut slot = |w: f32| {
            let r = Rect::from_min_size(pos2(x, pill.top() + 2.0), vec2(w, CONTROL_H));
            x += w;
            r
        };
        if stream_t > 0.0 && self.stop_button(ui, slot(SQUARE * stream_t), stream_t, s.streaming && !end_words, Mode::Stream) {
            self.end_stream();
        }
        if clip_t > 0.0 && self.stop_button(ui, slot(SQUARE * clip_t), clip_t, s.clipping && self.saving == 0, Mode::ReplayBuffer) {
            self.stop_clipping();
        }
        if end_t > 0.0 && show_button(ui, "end", slot(end_w), end) && s.streaming {
            self.end_stream();
        }
        if divider > 0.0 {
            // As far from the stop before it as from Record's box.
            let r = slot(DIVIDER * divider);
            ui.painter().vline(r.center().x - 1.0, r.y_range().shrink(8.0), Stroke::new(1.0, theme::fade(p.line2, divider)));
        }
        if show_button(ui, "record", slot(record_w), record) {
            if s.recording { self.stop_recording() } else { self.start_recording() }
        }
        slot(2.0);
        if show_button(ui, "clip", slot(clip_w), clip) {
            if s.clipping { self.save_clip() } else { self.start_replay_buffer() }
        }
        slot(2.0);

        let more = ui.interact(slot(MORE_W), Id::new("topbar_more"), Sense::click());
        let open = egui::Popup::is_id_open(ui.ctx(), more.id.with("menu"));
        let hv = theme::toggle(ui.ctx(), more.id.with("hv"), more.hovered() || open, theme::FAST);
        ui.painter().rect_filled(more.rect, ui_kit::RADIUS, theme::fade(p.control_h, hv));
        ui_kit::focus_ring(ui, &more, ui_kit::RADIUS);
        let turn = theme::toggle(ui.ctx(), more.id.with("turn"), open, theme::NORMAL);
        ui_kit::chevron(ui.painter(), more.rect.center(), 3.5, turn, theme::mix(p.text3, p.text, hv));
        more.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "More options"));
        let more = more.on_hover_cursor(egui::CursorIcon::PointingHand);
        let more = if open { more } else { more.on_hover_text(if capture::STREAMING { "Go live, scenes, clip length" } else { "Scenes, clip length" }) };
        ui_kit::menu_popup_keys(&more, false, 240.0, |ui| self.recorder_menu(ui));
    }

    /// The stop of the stream or of clipping, at the left of `slot` (cut to
    /// it while it opens), `t` of the way in. Quiet until pointed at, then
    /// the colour of what it stops: the action stays the bright thing in the
    /// bar. True when clicked.
    fn stop_button(&self, ui: &mut egui::Ui, slot: Rect, t: f32, enabled: bool, mode: Mode) -> bool {
        let p = theme::pal(ui);
        let rect = Rect::from_min_size(slot.left_top(), vec2(CONTROL_H, CONTROL_H));
        let (what, keys, color) = match mode {
            Mode::Stream => ("End stream", None, p.stream),
            Mode::Record => ("Stop recording", self.shortcut_keys(A::ToggleRecord), p.rec),
            Mode::ReplayBuffer => ("Stop clipping", self.shortcut_keys(A::ToggleBuffer), p.rec),
        };
        // Its target takes the gap after it too.
        let resp = ui.interact(slot, Id::new(("topbar_stop", what)), if enabled { Sense::click() } else { Sense::hover() });
        let hv = theme::toggle(ui.ctx(), resp.id.with("hv"), enabled && resp.hovered(), theme::FAST);
        let painter = ui.painter_at(slot);
        let alpha = t * if enabled || !self.rec_state.has(mode) { 1.0 } else { 0.4 };
        let drawn = if enabled && resp.is_pointer_button_down_on() { rect.shrink(0.5) } else { rect };
        painter.rect_filled(drawn, ui_kit::RADIUS, theme::fade(theme::mix(p.control_h, color, hv), alpha));
        // Its square has a touch of its colour, to tell two of them apart.
        let mark = if mode == Mode::Stream { theme::mix(p.text2, p.stream, 0.65) } else { p.text2 };
        painter.rect_filled(Rect::from_center_size(rect.center(), vec2(10.0, 10.0)), 2, theme::fade(theme::mix(mark, Color32::WHITE, hv), alpha));
        if t >= 1.0 {
            ui_kit::focus_ring(ui, &resp.clone().with_new_rect(rect), ui_kit::RADIUS);
        }
        crate::demo::mark(ui.ctx(), || format!("button:{what}"), resp.rect);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, what));
        let resp = if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp };
        resp.on_hover_text(with_keys(what.to_owned(), &keys)).clicked() && enabled
    }

    /// The recorder's ∨: Go live, or how the stream's going, then shortcuts
    /// to what's recorded and how far back a clip reaches. (What starts and
    /// stops the rest is in the bar.)
    fn recorder_menu(&mut self, ui: &mut egui::Ui) {
        let state = self.rec_state;
        if capture::STREAMING && !state.streaming {
            if Item::new("Go live…").icon(egui_phosphor::fill::BROADCAST).show(ui).clicked() {
                self.go_live_open = true;
                ui.close();
            }
            ui_kit::menu_sep(ui);
        }
        if state.streaming {
            for d in self.stream_status.get() {
                Item::new(d.name.clone()).icon(egui_phosphor::regular::BROADCAST).value(link_words(&d)).enabled(false).show(ui);
            }
            ui_kit::menu_sep(ui);
        }
        if Item::new("Sources").icon(icon::FADERS).value(self.sources_summary()).show(ui).clicked() {
            self.leave_for(Exit::To(Place::Sources));
        }
        // The scene shown, switched from anywhere (live while capturing),
        // and the preset in use (another needs a fresh capture: clipping
        // starts again, once asked; never while recording or streaming).
        if self.settings.scenes.len() > 1 {
            let shown = self.settings.active_scene;
            let scenes: Vec<(u64, String)> = self.settings.scenes.iter().map(|s| (s.id, s.name.clone())).collect();
            let now = self.settings.scene().map(|s| s.name.clone()).unwrap_or_default();
            let mut picked = None;
            ui_kit::submenu(ui, Item::new("Scene").icon(icon::MONITOR_PLAY).value(now), |ui| {
                for (id, name) in scenes {
                    if Item::new(name).check(id == shown).show(ui).clicked() {
                        picked = Some(id);
                    }
                }
            });
            if let Some(id) = picked {
                self.show_scene(id);
                ui.close();
            }
        }
        if self.settings.presets.len() > 1 {
            let using = self.settings.active_preset;
            let presets: Vec<(u64, String)> = self.settings.presets.iter().map(|p| (p.id, p.name.clone())).collect();
            let now = self.settings.preset().map(|p| p.name.clone()).unwrap_or_default();
            let locked = self.presets_locked();
            let mut picked = None;
            ui_kit::submenu(ui, Item::new("Preset").icon(icon::STACK).value(now), |ui| {
                for (id, name) in presets {
                    let item = Item::new(name).check(id == using);
                    let item = match &locked {
                        Some(why) if id != using => item.enabled(false).tip(why.clone()),
                        _ => item,
                    };
                    if item.show(ui).clicked() {
                        picked = Some(id);
                    }
                }
            });
            if let Some(id) = picked {
                self.pick_preset(id);
                ui.close();
            }
        }
        if state.streaming && Item::new("Streaming settings").icon(icon::GEAR).show(ui).clicked() {
            self.open_settings(crate::settings_ui::Pane::Streaming);
        }
        // How far back a clip reaches: while clipping, or for when it starts.
        if !(state.clipping || state.idle()) {
            return;
        }
        let words = crate::settings_ui::length_words(self.settings.replay_seconds);
        let mut picked = None;
        ui_kit::submenu(ui, Item::new("Clip length").icon(icon::TIMER).value(words), |ui| {
            for secs in crate::settings_ui::REPLAY_CHOICES {
                if Item::new(crate::settings_ui::length_words(secs)).check(self.settings.replay_seconds == secs).show(ui).clicked() {
                    picked = Some(secs);
                }
            }
            ui_kit::menu_sep(ui);
            if Item::new("Any length in Settings…").icon(icon::TEXT_T).show(ui).clicked() {
                self.open_settings(crate::settings_ui::Pane::Clipping);
                ui.close();
            }
        });
        if let Some(secs) = picked {
            self.settings.replay_seconds = secs;
            ui.close();
        }
    }
}

/// `what`, and the keys that do it.
fn with_keys(what: String, keys: &Option<Vec<String>>) -> String {
    keys.as_ref().map_or(what.clone(), |k| format!("{what}  ({})", ui_kit::key_text(k)))
}

/// A part of the bar in `rect`, whose id doesn't depend on what else is there.
fn child(ui: &mut egui::Ui, name: &str, rect: Rect, layout: egui::Layout) -> egui::Ui {
    ui.new_child(egui::UiBuilder::new().id(Id::new(("topbar", name))).max_rect(rect).layout(layout))
}

/// `btn` in `slot`, cut to it. True when clicked.
fn show_button(ui: &mut egui::Ui, name: &str, slot: Rect, btn: Btn<'_>) -> bool {
    let mut ui = child(ui, name, slot, egui::Layout::left_to_right(egui::Align::Center));
    // With room for the line round it.
    ui.set_clip_rect(slot.expand(2.0).intersect(ui.clip_rect()));
    let resp = btn.show(&mut ui);
    resp.clicked()
}

// --- The game's words ---

/// What the game's block shows.
struct Shown {
    name: String,
    icon: Option<egui::TextureHandle>,
    colour: Option<Color32>,
    /// Without an icon.
    glyph: &'static str,
}

/// The program of an open game's id, without the process it's told apart by
/// (`capture::running::instance`).
fn program(id: &str) -> &str {
    id.strip_prefix("pid:").and_then(|rest| rest.split_once(':')).map_or(id, |(_, app)| app)
}

/// A game's name as long as a menu takes.
fn short(name: &str) -> String {
    const MOST: usize = 40;
    if name.chars().count() <= MOST {
        return name.to_owned();
    }
    let cut: String = name.chars().take(MOST - 1).collect();
    format!("{}…", cut.trim_end())
}

/// What's happening, laid out on one line.
struct StateLine {
    parts: Vec<(Option<Color32>, String)>,
    width: f32,
}

const STATE_DOT: f32 = 6.0;
const STATE_GAP: f32 = 9.0;

/// What's happening from the longest way of saying it to the shortest: in
/// full, in a word each, and a dot each with only the first in a word.
fn state_lines(ui: &egui::Ui, p: &theme::Pal, doing: &[Doing]) -> [StateLine; 3] {
    let line = |parts: Vec<(Option<Color32>, String)>| {
        let width = |(dot, words): &(Option<Color32>, String)| {
            let words_w = if words.is_empty() { 0.0 } else { ui.painter().layout_no_wrap(words.clone(), state_font(), p.text2).size().x };
            words_w + if dot.is_some() { STATE_DOT } else { 0.0 } + if dot.is_some() && !words.is_empty() { 5.0 } else { 0.0 }
        };
        let width = parts.iter().map(width).sum::<f32>() + parts.windows(2).map(|w| gap_after(&w[0].1)).sum::<f32>();
        StateLine { parts, width }
    };
    [
        line(doing.iter().map(|d| (d.color, d.words.clone())).collect()),
        line(doing.iter().map(|d| (d.color, d.word.to_owned())).collect()),
        // The first last, for its words to follow its dot.
        line(doing.iter().enumerate().rev().map(|(i, d)| (d.color, if i == 0 { d.brief.clone() } else { String::new() })).collect()),
    ]
}

fn state_font() -> FontId {
    theme::font(theme::T_TINY, W::Medium)
}

fn gap_after(words: &str) -> f32 {
    if words.is_empty() { 4.0 } else { STATE_GAP }
}

impl StateLine {
    /// From `at`, the left end of its middle; cut to `room`.
    fn paint(&self, painter: &egui::Painter, at: Pos2, room: f32, p: &theme::Pal) {
        let end = at.x + room;
        let mut x = at.x;
        for (dot, words) in &self.parts {
            if let Some(color) = dot {
                painter.circle_filled(pos2(x + STATE_DOT / 2.0, at.y), STATE_DOT / 2.0, *color);
                x += STATE_DOT;
            }
            if !words.is_empty() {
                x += if dot.is_some() { 5.0 } else { 0.0 };
                let g = painter.layout_job(ui_kit::single_line_job(words, state_font(), p.text2, (end - x).max(1.0)));
                let w = g.size().x;
                painter.galley(pos2(x, at.y - g.size().y / 2.0), g, p.text2);
                x += w;
            }
            x += gap_after(words);
        }
    }
}

// --- The window ---

/// Minimise, maximise and close, at the right of `bar`, with Windows 11's
/// sizes. On a layer of their own over the dialogs, so the window can always
/// be put away. Returns where the maximise button is.
#[cfg(not(target_os = "macos"))]
fn window_buttons(ctx: &egui::Context, bar: Rect) -> Rect {
    let p = theme::ctx_pal(ctx);
    let (focused, maximized) = ctx.input(|i| (i.viewport().focused != Some(false), i.viewport().maximized.unwrap_or(false)));
    let all = Rect::from_min_max(pos2(bar.right() - 3.0 * BUTTON_W, bar.top()), bar.max);
    let place = |i: usize| Rect::from_min_size(pos2(all.left() + BUTTON_W * i as f32, all.top()), vec2(BUTTON_W, all.height()));
    let names = ["Minimize", if maximized { "Restore" } else { "Maximize" }, "Close"];
    let area = egui::Area::new(Id::new("window_buttons")).order(egui::Order::Tooltip).fixed_pos(all.min).constrain(false).sense(Sense::hover()).fade_in(false);
    area.show(ctx, |ui| {
        ui.allocate_rect(all, Sense::hover());
        for (i, name) in names.into_iter().enumerate() {
            let r = place(i);
            // Dragged too: a press let go here counts however it moved, and
            // the pointer stays an arrow (`ui_kit::pointer_cursor`).
            let resp = ui.interact(r, Id::new(("window_button", i)), Sense::click_and_drag());
            let clicked = resp.clicked() || resp.drag_stopped_by(egui::PointerButton::Primary) && resp.contains_pointer();
            let pressed = resp.is_pointer_button_down_on();
            let hv = theme::toggle(ctx, resp.id.with("hv"), resp.contains_pointer(), theme::FAST * 0.6);
            let quiet = if focused { p.text } else { theme::fade(p.text, 0.45) };
            let (fill, glyph) = if i == 2 {
                let red = Color32::from_rgb(0xC4, 0x2B, 0x1C);
                (theme::fade(red, hv * if pressed { 0.9 } else { 1.0 }), theme::mix(quiet, Color32::WHITE, hv))
            } else {
                (theme::fade(p.sel, hv * if pressed { 0.7 } else { 1.0 }), theme::mix(quiet, p.text, hv))
            };
            ui.painter().rect_filled(r, 0, fill);
            window_glyph(ui.painter(), r.center(), i, maximized, glyph);
            if resp.has_focus() {
                ui.painter().rect_stroke(r.shrink(3.0), 4, Stroke::new(2.0, p.text2), egui::StrokeKind::Inside);
            }
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
            if clicked {
                ctx.send_viewport_cmd(match i {
                    0 => egui::ViewportCommand::Minimized(true),
                    1 => egui::ViewportCommand::Maximized(!maximized),
                    _ => egui::ViewportCommand::Close,
                });
            }
        }
    });
    place(1)
}

/// A window button's sign, 10 points a side, in lines a pixel wide.
#[cfg(not(target_os = "macos"))]
fn window_glyph(painter: &egui::Painter, c: Pos2, which: usize, maximized: bool, color: Color32) {
    let ppp = painter.pixels_per_point();
    let round = |v: f32| (v * ppp).round() / ppp;
    let stroke = Stroke::new((1.0 * ppp).round().max(1.0) / ppp, color);
    let r = Rect::from_min_size(pos2(round(c.x - 5.0), round(c.y - 5.0)), vec2(round(10.0), round(10.0)));
    match which {
        0 => {
            painter.rect_filled(Rect::from_min_size(pos2(r.left(), round(c.y)), vec2(r.width(), stroke.width)), 0, color);
        }
        1 if maximized => {
            let step = round(2.0);
            painter.rect_stroke(Rect::from_min_max(pos2(r.left(), r.top() + step), pos2(r.right() - step, r.bottom())), 1, stroke, egui::StrokeKind::Inside);
            // The window behind it: its top and right sides.
            let half = stroke.width / 2.0;
            let behind = vec![pos2(r.left() + step + half, r.top() + step), pos2(r.left() + step + half, r.top() + half), pos2(r.right() - half, r.top() + half), pos2(r.right() - half, r.bottom() - step - half), pos2(r.right() - step, r.bottom() - step - half)];
            painter.add(egui::Shape::line(behind, stroke));
        }
        1 => {
            painter.rect_stroke(r, 1, stroke, egui::StrokeKind::Inside);
        }
        _ => {
            painter.line_segment([r.left_top(), r.right_bottom()], stroke);
            painter.line_segment([r.right_top(), r.left_bottom()], stroke);
        }
    }
}

/// Windows is told what the bar has where (`window_frame.rs`): `solid`, its
/// controls. Menus and dialogs over it are as last drawn.
#[cfg(windows)]
fn tell_windows(ctx: &egui::Context, bar: Rect, buttons: Rect, maximize: Rect, controls: impl Iterator<Item = Rect>) {
    let (dialog, over): (bool, Vec<Rect>) = ctx.memory(|m| {
        let over = m
            .layer_ids()
            .filter(|l| matches!(l.order, egui::Order::Middle | egui::Order::Foreground) && m.areas().is_visible(l))
            .filter_map(|l| m.area_rect(l.id))
            .filter(|r| r.intersects(bar))
            .collect();
        (m.top_modal_layer().is_some(), over)
    });
    let ppp = ctx.pixels_per_point();
    let px = |r: Rect| Rect::from_min_max((r.min.to_vec2() * ppp).to_pos2(), (r.max.to_vec2() * ppp).to_pos2());
    // Under a dialog the controls can't be used: all of the bar drags.
    let controls = controls.filter(|_| !dialog);
    let ends = [Rect::from_min_max(buttons.min, pos2(maximize.left(), buttons.bottom())), Rect::from_min_max(pos2(maximize.right(), buttons.top()), buttons.max)];
    crate::window_frame::set_zones(Zones {
        width: bar.right() * ppp,
        bar: bar.bottom() * ppp,
        buttons: px(buttons),
        maximize: px(maximize),
        solid: controls.chain(over).chain(ends).map(px).collect(),
    });
}

/// Dragging this (empty) part of the window moves it. Double-clicking zooms
/// it, as a title bar does. (On Windows the system does both.)
fn drag_window_area(ui: &egui::Ui, rect: Rect, id: &str) {
    if cfg!(windows) {
        return;
    }
    let resp = ui.interact(rect, Id::new(("drag_window", id)), Sense::click_and_drag().difference(Sense::FOCUSABLE));
    // Only its own empty space: on a button or field in it, the button gets
    // the click and the drag (egui hands a drag to whatever senses drags, so
    // this asks which widget the pointer is on).
    // (The ids first, then each looked up: egui's locks don't nest.)
    let under: Vec<Id> = ui.ctx().interaction_snapshot(|s| s.contains_pointer.iter().copied().collect());
    let mine = under.into_iter().all(|w| w == resp.id || !is_interactive(ui.ctx(), w));
    if !mine {
        return;
    }
    if resp.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        #[cfg(target_os = "linux")]
        let_go(ui.ctx());
    }
    if resp.double_clicked() {
        let max = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
    }
}

/// Whether widget `id` (as drawn last frame) takes clicks or drags.
fn is_interactive(ctx: &egui::Context, id: Id) -> bool {
    ctx.read_response(id).is_some_and(|r| r.sense.senses_click() || r.sense.senses_drag())
}

/// A dialog's scrim covers the bar: the window is still dragged by it.
#[cfg(not(windows))]
fn while_a_dialog_is_open(ctx: &egui::Context, bar: Rect) {
    if ctx.memory(|m| m.top_modal_layer().is_none()) {
        return;
    }
    let rect = bar.with_max_x(bar.right() - if OWN_BUTTONS { 3.0 * BUTTON_W } else { 0.0 });
    let area = egui::Area::new(Id::new("topbar_over_dialog")).order(egui::Order::Tooltip).fixed_pos(rect.min).constrain(false).sense(Sense::hover()).fade_in(false);
    area.show(ctx, |ui| {
        ui.allocate_rect(rect, Sense::hover());
        drag_window_area(ui, rect, "topbar_over_dialog");
    });
}

// --- Linux: the window's edges, which are ours too ---

/// How far in from the window's edge it's resized.
#[cfg(target_os = "linux")]
const EDGE: f32 = 5.0;

/// The edges of a window without a frame: a hairline, and dragging them
/// resizes it. Not while it fills the screen.
#[cfg(target_os = "linux")]
pub fn window_edges(ctx: &egui::Context) {
    use egui::{CursorIcon, ResizeDirection as To};
    if ctx.input(|i| i.viewport().maximized == Some(true) || i.viewport().fullscreen == Some(true)) {
        return;
    }
    let p = theme::ctx_pal(ctx);
    let all = ctx.content_rect();
    ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::new("window_line"))).rect_stroke(all, 0, Stroke::new(1.0, p.line2), egui::StrokeKind::Inside);
    let strips = [all.with_max_y(all.top() + EDGE), all.with_min_y(all.bottom() - EDGE), all.with_max_x(all.left() + EDGE), all.with_min_x(all.right() - EDGE)];
    for (i, strip) in strips.into_iter().enumerate() {
        let area = egui::Area::new(Id::new(("window_edge", i))).order(egui::Order::Tooltip).fixed_pos(strip.min).constrain(false).sense(Sense::hover()).fade_in(false);
        area.show(ctx, |ui| {
            let resp = ui.allocate_rect(strip, Sense::drag().difference(Sense::FOCUSABLE));
            let Some(to) = resp.interact_pointer_pos().or(resp.hover_pos()).and_then(|at| edge_at(all, at)) else { return };
            ctx.set_cursor_icon(match to {
                To::North | To::South => CursorIcon::ResizeVertical,
                To::East | To::West => CursorIcon::ResizeHorizontal,
                To::NorthWest | To::SouthEast => CursorIcon::ResizeNwSe,
                To::NorthEast | To::SouthWest => CursorIcon::ResizeNeSw,
            });
            if resp.is_pointer_button_down_on() && ctx.input(|i| i.pointer.primary_pressed()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(to));
                let_go(ctx);
            }
        });
    }
}

/// The edge or corner of `window` at `at` (corners reach further along).
#[cfg(target_os = "linux")]
fn edge_at(window: Rect, at: Pos2) -> Option<egui::ResizeDirection> {
    use egui::ResizeDirection as To;
    let near = |d: f32, reach: f32| d < reach;
    let (l, r, t, b) = (at.x - window.left(), window.right() - at.x, at.y - window.top(), window.bottom() - at.y);
    if !near(l.min(r).min(t).min(b), EDGE) {
        return None;
    }
    let corner = 3.0 * EDGE;
    Some(match (near(l, corner), near(r, corner), near(t, corner), near(b, corner)) {
        (true, _, true, _) => To::NorthWest,
        (_, true, true, _) => To::NorthEast,
        (true, _, _, true) => To::SouthWest,
        (_, true, _, true) => To::SouthEast,
        (true, ..) => To::West,
        (_, true, ..) => To::East,
        (_, _, true, _) => To::North,
        _ => To::South,
    })
}

/// The desktop took the pointer over to move or resize the window, and
/// keeps the button's release to itself: egui is told next frame.
#[cfg(target_os = "linux")]
fn let_go(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(Id::new("topbar_let_go"), true));
    ctx.request_repaint();
}

/// See [`let_go`]. Call from the app's `raw_input_hook`.
#[cfg(target_os = "linux")]
pub fn release_pointer(ctx: &egui::Context, raw: &mut egui::RawInput) {
    if ctx.data_mut(|d| d.remove_temp::<bool>(Id::new("topbar_let_go"))).is_none() {
        return;
    }
    let (at, modifiers) = ctx.input(|i| (i.pointer.latest_pos(), i.modifiers));
    if let Some(pos) = at {
        raw.events.insert(0, egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window 1000 px wide at 100%, a control in its bar.
    fn zones() -> Zones {
        let rect = |l: f32, r: f32| Rect::from_min_max(pos2(l, 0.0), pos2(r, 48.0));
        Zones { width: 1000.0, bar: 48.0, buttons: rect(862.0, 1000.0), maximize: rect(908.0, 954.0), solid: vec![rect(92.0, 300.0), rect(862.0, 908.0), rect(954.0, 1000.0)] }
    }

    #[test]
    fn hit_in_a_window() {
        let z = zones();
        let hit = |x: f32, y: f32| z.hit(pos2(x, y), Some(8.0));
        assert_eq!(hit(500.0, 20.0), Hit::Caption);
        assert_eq!(hit(200.0, 20.0), Hit::Client, "a control");
        assert_eq!(hit(500.0, 60.0), Hit::Client, "the page");
        assert_eq!(hit(930.0, 20.0), Hit::Maximize);
        assert_eq!(hit(980.0, 20.0), Hit::Client, "close");
        assert_eq!((hit(3.0, 2.0), hit(200.0, 2.0), hit(997.0, 2.0)), (Hit::TopLeft, Hit::Top, Hit::TopRight));
        // The edge is thinner over the window's buttons.
        assert_eq!((hit(930.0, 2.0), hit(930.0, 5.0)), (Hit::Top, Hit::Maximize));
    }

    #[test]
    fn hit_maximised() {
        // Nothing resizes: the buttons reach the screen's corner.
        let z = zones();
        let hit = |x: f32, y: f32| z.hit(pos2(x, y), None);
        assert_eq!((hit(0.0, 0.0), hit(500.0, 0.0)), (Hit::Caption, Hit::Caption));
        assert_eq!((hit(930.0, 0.0), hit(999.0, 0.0)), (Hit::Maximize, Hit::Client));
        assert_eq!(Zones::NONE.hit(pos2(5.0, 0.0), None), Hit::Client, "without a bar");
    }

    #[test]
    fn hit_menu_over_maximise() {
        let mut z = zones();
        z.solid.push(Rect::from_min_max(pos2(850.0, 40.0), pos2(1000.0, 300.0)));
        assert_eq!(z.hit(pos2(930.0, 44.0), None), Hit::Client);
    }

    /// What gives way, in order, as the window narrows.
    #[test]
    fn narrower() {
        // Clipping, on Windows: about what it measures.
        let n = Needs { fixed: 330.0, notes: 0.0, hints: 60.0, labels: 60.0, name: 160.0 };
        assert_eq!(fit(1294.0, n), Fit { hints: true, labels: true, notes: true, name: 160.0 });
        assert_eq!(fit(600.0, n), Fit { hints: false, labels: true, notes: true, name: 160.0 });
        assert_eq!(fit(500.0, n), Fit { hints: false, labels: true, notes: true, name: 110.0 });
        assert_eq!(fit(414.0, n), Fit { hints: false, labels: false, notes: true, name: 84.0 });
        assert_eq!(fit(350.0, n).name, 0.0);
        // The notes only go when even their short form has no room.
        assert!(fit(414.0, Needs { notes: 60.0, ..n }).notes);
        assert!(!fit(414.0, Needs { notes: 100.0, ..n }).notes);
    }

    /// Both drawings of the mark are read whole: the arc stands on its left
    /// and is open on the right, the dot fills under it.
    #[test]
    fn mark_drawn() {
        for px in [24, 30, 36, 48] {
            let (hold, moment) = mark_shapes(px);
            let (arc, dot) = (coverage(&hold, px), coverage(&moment, px));
            let at = |of: &[u8], x: f32, y: f32| of[(y * px as f32) as usize * px + (x * px as f32) as usize];
            assert_eq!((at(&arc, 0.15, 0.8), at(&arc, 0.8, 0.8), at(&arc, 0.5, 0.12)), (255, 0, 255), "{px}");
            assert_eq!((at(&dot, 0.6, 0.77), at(&dot, 0.15, 0.8)), (255, 0), "{px}");
        }
    }

    /// The window's drag area with a button on it, the pointer over both:
    /// no lock taken inside another (it froze the app).
    #[test]
    fn drag_area_over_a_button() {
        if cfg!(windows) {
            return;
        }
        let ctx = egui::Context::default();
        let at = pos2(40.0, 20.0);
        for events in [vec![egui::Event::PointerMoved(at)], vec![], vec![]] {
            let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))), events, ..Default::default() };
            let mut out = ctx.run_ui(raw, |ui| {
                let rect = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 52.0));
                drag_window_area(ui, rect, "test");
                ui.put(Rect::from_min_size(pos2(20.0, 10.0), vec2(60.0, 30.0)), egui::Button::new("Button"));
            });
            out.textures_delta.clear();
        }
    }
}
