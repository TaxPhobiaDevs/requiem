//! The window around the pages: the rail with the app's places, page
//! headings and toasts. (The bar over them is `topbar.rs`.)
//!
//! - **The rail** holds the places (Clips, Sources, Settings) as big filled
//!   icons with a word under them, so a place can't be mistaken for a filter.
//! - **Toasts** rise in at the bottom, say what happened with an icon, and
//!   can carry one action (Undo, Show).

use std::time::{Duration, Instant};

use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, vec2};

use crate::nav::{Exit, Place};
use crate::theme::{self, W, icon};
use crate::ui_kit::{self, Btn, Kind};
use crate::ui_kit::Dismissed as _;
use crate::{App, Page, thumbs};

/// The rail's width.
pub const RAIL_W: f32 = 78.0;
/// The height of a page's heading row.
pub const HEAD_H: f32 = 44.0;

/// macOS: the window's buttons (close, minimise, fullscreen) centred in a
/// title bar as tall as the top bar (`topbar::H`), as Finder's are: an empty
/// toolbar in the unified style does it, and macOS keeps them there through
/// resizing, fullscreen and focus (moving the buttons by hand has to be
/// redone after each, and flickers).
#[cfg(target_os = "macos")]
pub fn centre_window_buttons(window: &impl raw_window_handle::HasWindowHandle) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSToolbar, NSView, NSWindowToolbarStyle};
    use objc2_foundation::NSString;
    use raw_window_handle::RawWindowHandle;
    let Ok(handle) = window.window_handle() else { return };
    let RawWindowHandle::AppKit(h) = handle.as_raw() else { return };
    let Some(mtm) = MainThreadMarker::new() else { return };
    // SAFETY: eframe's AppKit handle points at the live content NSView, and
    // this runs on the main thread (checked above).
    let view: &NSView = unsafe { h.ns_view.cast::<NSView>().as_ref() };
    let Some(window) = view.window() else { return };
    let toolbar = NSToolbar::initWithIdentifier(mtm.alloc(), &NSString::from_str("requiem"));
    window.setToolbar(Some(&toolbar));
    window.setToolbarStyle(NSWindowToolbarStyle::Unified);
    place_window_buttons(view);
}

/// macOS: the window's buttons centred over the rail (the toolbar centres
/// them up and down; across, macOS puts them nearer the edge). macOS lays
/// them out again now and then (resizing, fullscreen, focus), so this runs
/// every frame; it only moves them when they've moved.
#[cfg(target_os = "macos")]
pub fn keep_window_buttons(window: &impl raw_window_handle::HasWindowHandle) {
    use objc2_app_kit::NSView;
    use raw_window_handle::RawWindowHandle;
    let Ok(handle) = window.window_handle() else { return };
    let RawWindowHandle::AppKit(h) = handle.as_raw() else { return };
    if objc2::MainThreadMarker::new().is_none() {
        return;
    }
    // SAFETY: eframe's AppKit handle points at the live content NSView, on
    // the main thread (checked above).
    let view: &NSView = unsafe { h.ns_view.cast::<NSView>().as_ref() };
    place_window_buttons(view);
}

#[cfg(target_os = "macos")]
fn place_window_buttons(view: &objc2_app_kit::NSView) {
    use objc2_app_kit::{NSWindowButton, NSWindowStyleMask};
    let Some(window) = view.window() else { return };
    // Fullscreen keeps a window's toolbar on screen: ours is empty (it's only
    // there to centre the buttons), so it showed as a grey bar over the
    // picture. Hidden while fullscreen, back after.
    let fullscreen = window.styleMask().contains(NSWindowStyleMask::FullScreen);
    if let Some(toolbar) = window.toolbar()
        && toolbar.isVisible() == fullscreen
    {
        toolbar.setVisible(!fullscreen);
    }
    let buttons = [NSWindowButton::CloseButton, NSWindowButton::MiniaturizeButton, NSWindowButton::ZoomButton];
    // Each button's frame is its own size; they're spaced evenly, centred
    // as a group over the rail.
    let frames: Vec<_> = buttons.iter().filter_map(|b| window.standardWindowButton(*b)).collect();
    let Some(first) = frames.first() else { return };
    let w = first.frame().size.width;
    let gap = frames.get(1).map_or(6.0, |b| b.frame().origin.x - first.frame().origin.x - w);
    let group = w * frames.len() as f64 + gap * (frames.len() as f64 - 1.0);
    let left = ((RAIL_W as f64 - group) / 2.0).round();
    for (i, b) in frames.iter().enumerate() {
        let mut f = b.frame();
        let x = left + i as f64 * (w + gap);
        if (f.origin.x - x).abs() > 0.5 {
            f.origin.x = x;
            b.setFrameOrigin(f.origin);
        }
    }
}

/// How round the page's top-left corner is, in the frame the top bar and the
/// rail make round it: Windows 11's own window corners.
pub const PAGE_CORNER: u8 = 8;

/// The hairline round a page's top and left edges, on its outermost pixel.
/// Drawn over the page.
pub fn page_edge(painter: &egui::Painter, page: Rect, color: Color32) {
    let (l, t) = (page.left() + 0.5, page.top() + 0.5);
    let r = PAGE_CORNER as f32 - 0.5;
    let mut points = vec![Pos2::new(l, page.bottom())];
    // The corner, a quarter circle from the left edge round to the top.
    let steps = 8;
    for i in 0..=steps {
        let a = std::f32::consts::PI + std::f32::consts::FRAC_PI_2 * i as f32 / steps as f32;
        points.push(Pos2::new(l + r + r * a.cos(), t + r + r * a.sin()));
    }
    points.push(Pos2::new(page.right(), t));
    painter.add(egui::Shape::line(points, Stroke::new(1.0, color)));
}

/// Windows: the window goes on drawing while it's held to move or resize
/// it. Windows runs a loop of its own then, till the mouse is let go, and
/// the app's own loop (which says when to draw next: the preview, the
/// meters) waits, so the window stood still the whole time; a timer on it
/// asks for a picture every 15 ms meanwhile. Once (every frame, it's seen
/// it's done).
#[cfg(target_os = "windows")]
pub fn keep_drawing_while_held(window: &impl raw_window_handle::HasWindowHandle) {
    use raw_window_handle::RawWindowHandle;
    use std::sync::atomic::{AtomicIsize, Ordering};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Gdi::{RDW_INTERNALPAINT, RedrawWindow};
    use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer, WM_ENTERSIZEMOVE, WM_EXITSIZEMOVE, WM_TIMER};
    /// The timer's id on the window ("HC").
    const TIMER: usize = 0x4843;
    /// The window it's done for.
    static DONE: AtomicIsize = AtomicIsize::new(0);
    // Its messages first: the timer started and stopped with the loop,
    // each tick a picture asked for (Windows sends the window a paint, which
    // the app draws on).
    unsafe extern "system" fn held(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
        // SAFETY: Windows calls this on the window's own thread, for the
        // window it was set on.
        unsafe {
            match msg {
                WM_ENTERSIZEMOVE => {
                    SetTimer(Some(hwnd), TIMER, 15, None);
                }
                WM_EXITSIZEMOVE => {
                    let _ = KillTimer(Some(hwnd), TIMER);
                }
                WM_TIMER if wparam.0 == TIMER => {
                    let _ = RedrawWindow(Some(hwnd), None, None, RDW_INTERNALPAINT);
                    return LRESULT(0);
                }
                _ => {}
            }
            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
    }
    let Ok(handle) = window.window_handle() else { return };
    let RawWindowHandle::Win32(h) = handle.as_raw() else { return };
    let raw = h.hwnd.get();
    if DONE.load(Ordering::Relaxed) == raw {
        return;
    }
    // SAFETY: our live top-level window, on its own thread (this one).
    if unsafe { SetWindowSubclass(HWND(raw as *mut _), Some(held), 1, 0) }.as_bool() {
        DONE.store(raw, Ordering::Relaxed);
    }
}

/// Windows: the window cloaked (`on`), or not: the desktop's compositor
/// keeps a cloaked window off the screen (and out of the taskbar) while it's
/// shown and drawn. See `App::start_in_tray`.
#[cfg(target_os = "windows")]
pub fn cloak(window: &impl raw_window_handle::HasWindowHandle, on: bool) {
    use raw_window_handle::RawWindowHandle;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};
    use windows::core::BOOL;
    let Ok(handle) = window.window_handle() else { return };
    let RawWindowHandle::Win32(h) = handle.as_raw() else { return };
    let hwnd = HWND(h.hwnd.get() as *mut _);
    let on = BOOL::from(on);
    // SAFETY: `hwnd` is our live top-level window; the attribute takes a BOOL.
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, &on as *const _ as *const _, size_of::<BOOL>() as u32);
    }
}

/// Windows: the window to the front, with the focus. Shown from the tray it
/// isn't: restored from minimized (`App::hide_window`), it's made active
/// within the app only, while the taskbar, just clicked, keeps the front, and
/// it stays at the back, where minimizing put it. egui's `Focus` does nothing
/// then, as winit counts it as focused already. Where Windows won't let an
/// app in the background take the front, a press of Alt first lets it, as
/// winit does for `Focus`.
#[cfg(target_os = "windows")]
pub fn to_front(window: &impl raw_window_handle::HasWindowHandle) {
    use raw_window_handle::RawWindowHandle;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Input::KeyboardAndMouse::{INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, MapVirtualKeyW, SendInput, VK_LMENU, VK_MENU};
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};
    let Ok(handle) = window.window_handle() else { return };
    let RawWindowHandle::Win32(h) = handle.as_raw() else { return };
    let hwnd = HWND(h.hwnd.get() as *mut _);
    // SAFETY: `hwnd` is our live top-level window; the inputs are whole
    // keyboard INPUTs, their size given.
    unsafe {
        if GetForegroundWindow() == hwnd || SetForegroundWindow(hwnd).as_bool() {
            return;
        }
        let scan = MapVirtualKeyW(u32::from(VK_MENU.0), MAPVK_VK_TO_VSC) as u16;
        let alt = |flags| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_LMENU, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 } } };
        SendInput(&[alt(KEYEVENTF_EXTENDEDKEY), alt(KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP)], size_of::<INPUT>() as i32);
        let _ = SetForegroundWindow(hwnd);
    }
}

/// macOS's cloak: the window made fully transparent (`on`), or opaque again.
/// While it's transparent nothing of it shows, though it's on screen and
/// drawn. See `App::start_in_tray`.
#[cfg(target_os = "macos")]
pub fn cloak(window: &impl raw_window_handle::HasWindowHandle, on: bool) {
    if let Some(window) = ns_window(window) {
        window.setAlphaValue(if on { 0.0 } else { 1.0 });
    }
}

/// macOS: the app in the Dock (with its menu bar, and in Cmd-Tab) while its
/// window is out, and not while it's in the menu bar (`shown`: false), as
/// menu bar apps do: an "accessory" app, in Apple's words. Hidden there, it
/// stayed in the Dock, where clicking it did nothing. Shown again, the window
/// takes the focus as before (egui's `Focus` makes the app the active one).
#[cfg(target_os = "macos")]
pub fn show_in_dock(shown: bool) {
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy as Policy};
    let Some(mtm) = objc2::MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(mtm);
    let policy = if shown { Policy::Regular } else { Policy::Accessory };
    if app.activationPolicy() != policy {
        app.setActivationPolicy(policy);
    }
}

/// macOS: whether the window is on screen (ordered in), as AppKit has it.
#[cfg(target_os = "macos")]
pub fn window_shown(window: &impl raw_window_handle::HasWindowHandle) -> bool {
    ns_window(window).is_some_and(|w| w.isVisible())
}

/// macOS: eframe's window, on the main thread.
#[cfg(target_os = "macos")]
fn ns_window(window: &impl raw_window_handle::HasWindowHandle) -> Option<objc2::rc::Retained<objc2_app_kit::NSWindow>> {
    use objc2_app_kit::NSView;
    use raw_window_handle::RawWindowHandle;
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::AppKit(h) = handle.as_raw() else { return None };
    objc2::MainThreadMarker::new()?;
    // SAFETY: eframe's AppKit handle points at the live content NSView, and
    // this runs on the main thread (checked above).
    let view: &NSView = unsafe { h.ns_view.cast::<NSView>().as_ref() };
    view.window()
}

/// Which screen's keyboard shortcuts to show.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Keys {
    Player,
    Editor,
}

/// What a toast's button does.
#[derive(Clone)]
pub enum ToastAction {
    /// Open the clip in the player.
    Show(std::path::PathBuf),
    /// Put clips just moved to the Bin back.
    Undelete(crate::library::Binned),
    /// Undo the last change to the Sources page's sources (one removed).
    UndoSources,
    /// Stop the import from other apps that's running.
    CancelTransfer,
    /// Open Settings at this pane.
    Settings(crate::settings_ui::Pane),
}

#[derive(Clone)]
pub struct Toast {
    pub text: String,
    pub icon: &'static str,
    pub error: bool,
    pub at: Instant,
    pub action: Option<(String, ToastAction)>,
    pub for_: Duration,
}

impl App {
    /// The rail: the app's places, top to bottom.
    pub(crate) fn rail(&mut self, ui: &mut egui::Ui) {
        let p = theme::pal(ui);
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0, p.ground);
        // The first place's pill is centred on the page heading's row, level
        // with its title and buttons.
        let top = rect.top() + 5.0;
        let on = match self.page {
            Page::Clips | Page::View | Page::Edit => Page::Clips,
            Page::VoiceReview | Page::Settings => Page::Settings,
            Page::Sources => Page::Sources,
        };
        let places = [
            (Page::Clips, egui_phosphor::fill::FILM_SLATE, "Clips", None),
            (Page::Sources, egui_phosphor::fill::FADERS, "Sources", Some("What goes into your clips: the picture, your mic, the game's sound".to_owned())),
            (Page::Settings, egui_phosphor::fill::GEAR_SIX, "Settings", Some(format!("Settings  ({})", crate::hotkey_label_cmd(",")))),
        ];
        let mut y = top;
        for (page, glyph, label, tip) in places {
            let r = Rect::from_min_size(Pos2::new(rect.center().x - 32.0, y), vec2(64.0, 58.0));
            let resp = ui.interact(r, egui::Id::new(("rail", label)), Sense::click());
            // About to open Sources: its preview and meters start now, so
            // they're running by the time it shows.
            if page == Page::Sources && resp.hovered() {
                self.sources_warm = Some(Instant::now());
            }
            let chosen = on == page;
            rail_cell(ui, r, resp.id, glyph, label, resp.hovered(), chosen);
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            let resp = match tip {
                Some(t) => resp.on_hover_text(t),
                None => resp,
            };
            if resp.clicked() && (!chosen || self.page != page) {
                self.page = page;
            }
            y += 66.0;
        }
        // Feedback, at the bottom: not one of the places, so apart from them.
        let feedback = Rect::from_min_size(Pos2::new(rect.center().x - 32.0, rect.bottom() - 66.0), vec2(64.0, 58.0));
        let feedback = (feedback.top() >= y + 4.0).then_some(feedback);
        if let Some(choice) = feedback.and_then(|r| crate::feedback::item(ui, r)) {
            self.feedback(ui.ctx(), choice);
        }
    }

    /// What's recorded, in a few words: "osu!, mic, desktop".
    pub(crate) fn sources_summary(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        match &self.settings.capture {
            crate::settings::CaptureTarget::Apps { apps, .. } if !apps.is_empty() => {
                parts.extend(apps.iter().take(2).map(|a| a.name.clone()));
                if apps.len() > 2 {
                    parts.push(format!("{} more", apps.len() - 2));
                }
            }
            _ => parts.push("screen".into()),
        }
        for s in self.settings.audio_sources.iter().filter(|s| s.enabled) {
            parts.push(match &s.kind {
                crate::settings::SourceKind::Microphone { .. } => "mic".into(),
                crate::settings::SourceKind::Desktop { .. } => "desktop".into(),
                crate::settings::SourceKind::Output { .. } => "output".into(),
                crate::settings::SourceKind::App { app_name, .. } => app_name.clone(),
                crate::settings::SourceKind::Game => "game".into(),
                crate::settings::SourceKind::Video { .. } => "video".into(),
            });
        }
        parts.dedup();
        parts.join(", ")
    }

    /// A page's heading row: the title, and whatever `left` adds after it.
    pub(crate) fn page_head(&mut self, ui: &mut egui::Ui, title: &str, left: impl FnOnce(&mut Self, &mut egui::Ui)) {
        self.page_head_folding(ui, title, |app, ui, _| left(app, ui));
    }

    /// [`Self::page_head`] for a heading with things it can fold away when
    /// it's narrow (`left` gets `tight`: put them in a menu).
    pub(crate) fn page_head_folding(&mut self, ui: &mut egui::Ui, title: &str, left: impl FnOnce(&mut Self, &mut egui::Ui, bool)) {
        let p = theme::pal(ui);
        let rect = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), HEAD_H));
        ui.allocate_ui_with_layout(rect.size(), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_height(HEAD_H);
            ui.add_space(0.0);
            if !title.is_empty() {
                ui.label(theme::text(title, theme::T_PAGE, W::Semibold).color(p.text));
                ui.add_space(6.0);
            }
            // Folded only when all of it doesn't fit, as wide as it was last
            // drawn in full (its search can shrink, so that counts at its
            // smallest).
            let key = egui::Id::new(("page_head_left", std::mem::discriminant(&self.page), title));
            let full = ui.data(|d| d.get_temp::<f32>(key)).unwrap_or(0.0);
            let rest = Rect::from_min_max(ui.cursor().min, rect.max);
            let tight = full > rest.width();
            let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(rest).layout(egui::Layout::left_to_right(egui::Align::Center)));
            left(self, &mut lui, tight);
            if !tight {
                let used = lui.min_rect().width();
                let give = if title.is_empty() { 0.0 } else { ui_kit::SEARCH_W - 80.0 };
                ui.data_mut(|d| d.insert_temp(key, (used - give).max(0.0)));
            }
        });
    }

    /// A toast: what just happened, at the bottom of the window, rising in
    /// and coming into focus.
    pub(crate) fn toasts(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let Some(t) = self.toast.clone() else { return };
        let age = t.at.elapsed();
        let hovered = ctx.data(|d| d.get_temp::<bool>(egui::Id::new("toast_hovered"))).unwrap_or(false);
        if hovered {
            // Kept while the pointer is on it.
            if let Some(toast) = &mut self.toast {
                toast.at = Instant::now() - Duration::from_millis(400).min(age);
            }
        }
        if age > t.for_ + Duration::from_millis(250) {
            self.toast = None;
            return;
        }
        let p = theme::ctx_pal(ctx);
        let rise = theme::ease_out((age.as_secs_f32() / theme::SLOW).min(1.0));
        // Its opacity comes with the focus; it leaves with a plain fade.
        let focus = (age.as_secs_f32() / ui_kit::FOCUS_SECS).min(1.0);
        let fade_out = 1.0 - ((age.as_secs_f32() - t.for_.as_secs_f32()) / 0.25).clamp(0.0, 1.0);
        // Every frame while it moves (the page otherwise repaints only now and then).
        if rise < 1.0 || focus < 1.0 || fade_out < 1.0 {
            ctx.request_repaint();
        } else if hovered {
            ui_kit::repaint_after(ctx, Duration::from_millis(100));
        } else {
            ui_kit::repaint_after(ctx, t.for_.saturating_sub(age));
        }
        let bottom = self.toast_bottom;
        let mut act = None;
        let mut close = false;
        let area = egui::Area::new(egui::Id::new("toast"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_BOTTOM, vec2(self.toast_x_offset, -bottom + 14.0 * (1.0 - rise)))
            .fade_in(false)
            .interactable(t.action.is_some())
            .show(ctx, |ui| {
                ui.multiply_opacity(fade_out);
                let frame = egui::Frame::new()
                    .fill(p.pop)
                    .stroke(Stroke::new(1.0, if p.dark { Color32::from_white_alpha(18) } else { Color32::from_black_alpha(20) }))
                    .corner_radius(ui_kit::CARD_RADIUS)
                    .shadow(ui.visuals().popup_shadow)
                    .inner_margin(egui::Margin { left: 12, right: if t.action.is_some() { 6 } else { 14 }, top: 6, bottom: 6 });
                ui_kit::focus_in(ui, focus, frame, |ui| {
                        ui.horizontal(|ui| {
                            ui.set_min_height(28.0);
                            ui.spacing_mut().item_spacing.x = 10.0;
                            let icon_color = if t.error { p.danger } else { p.text2 };
                            ui.label(theme::ic(t.icon, 15.0).color(icon_color));
                            ui.add(egui::Label::new(theme::text(&t.text, theme::T_BODY, W::Medium).color(p.text)).wrap_mode(egui::TextWrapMode::Extend));
                            if let Some((label, a)) = &t.action {
                                if Btn::normal(label.clone()).small().show(ui).clicked() {
                                    act = Some(a.clone());
                                }
                                if Btn::icon(Kind::Ghost, icon::X).small().tip("Close").show(ui).clicked() {
                                    close = true;
                                }
                            }
                        });
                });
            });
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("toast_hovered"), area.response.contains_pointer()));
        // Another toast, another width: centred from its first frame.
        ui_kit::keep_centred(ctx, egui::Id::new("toast"), area.response.rect.size());
        if close {
            self.toast = None;
        }
        if let Some(a) = act {
            self.toast = None;
            match a {
                ToastAction::Show(clip) => {
                    let _ = frame;
                    self.leave_for(Exit::To(Place::View(clip)));
                }
                ToastAction::Undelete(binned) => self.undelete(binned),
                ToastAction::UndoSources => self.undo_arrangement(),
                ToastAction::CancelTransfer => self.cancel_transfer(),
                ToastAction::Settings(pane) => self.open_settings(pane),
            }
        }
    }
}

impl App {
    /// The keyboard shortcuts of the player or the editor.
    pub(crate) fn keys_dialog(&mut self, ctx: &egui::Context) {
        let Some(which) = self.show_keys else { return };
        let rows: &[(&str, &str)] = match which {
            Keys::Player => &[
                ("Space  K", "Play or pause"),
                ("← →", "Back or ahead 5 seconds"),
                ("J  L", "Back or ahead 10 seconds"),
                (",  .", "One frame back or ahead"),
                ("[  ]", "Previous or next moment"),
                ("B", "Add a marker, or take it away"),
                ("Home  End", "Start or end"),
                ("Scroll", "Scrub"),
                ("M", "Mute"),
                ("<  >", "Slower or faster"),
                ("F", "Fullscreen"),
                ("Q  E", "Previous or next clip"),
                ("F2", "Rename"),
                ("Delete", "Delete the clip"),
                ("Esc", "Back to your clips"),
            ],
            Keys::Editor => &[
                ("Space", "Play or pause"),
                ("← →", "One frame back or ahead"),
                ("Shift ← →", "One second back or ahead"),
                ("I  O", "Start or end here"),
                ("S", "Split at the playhead"),
                ("Delete", "Cut out the part at the playhead"),
                ("↑ ↓", "Previous or next cut"),
                ("C", "Crop the picture  (Enter when done)"),
                ("Home  End", "Go to the start or end"),
                ("Cmd Z", "Undo  (Shift for redo)"),
                ("N", "Snapping on or off"),
                ("M", "Mute (as in the player)"),
                ("+  −  \\", "Zoom in, out, or to fit"),
                ("Cmd scroll", "Zoom the timeline"),
                ("Shift scroll", "Move along the timeline"),
                ("Drag the volume line", "Change a track's volume"),
                ("Double-click it", "Add a volume point"),
                ("Right-click a point", "Remove it"),
                ("Cmd S", "Save"),
                ("Shift Cmd S", "Save as a new clip"),
                ("F2", "Rename"),
                ("Esc", "Back, asking first if there are changes"),
            ],
        };
        let mut close = false;
        let modal = ui_kit::dialog(ctx, "keys_dialog", 440.0, |ui| {
            ui_kit::dialog_title(ui, "Keyboard shortcuts");
            let p = theme::pal(ui);
            egui::Grid::new("keys_grid").num_columns(2).spacing(vec2(18.0, 8.0)).show(ui, |ui| {
                for (k, what) in rows {
                    // "Cmd" is the command key: Ctrl off a Mac.
                    // ↑ and ↓ aren't in the app's text font (they showed as
                    // squares), so they're drawn with the icon font's arrows.
                    let keys = k.replace("Cmd", crate::shortcuts::cmd_name()).replace('↑', icon::ARROW_UP).replace('↓', icon::ARROW_DOWN);
                    ui.label(theme::text(keys, theme::T_BODY, W::Semibold).color(p.text));
                    ui.label(theme::text(*what, theme::T_BODY, W::Regular).color(p.text2));
                    ui.end_row();
                }
            });
            ui_kit::dialog_buttons(ui, |ui| {
                close = ui.add(ui_kit::button("Done", false)).clicked();
            });
        });
        if close || modal.dismissed() {
            self.show_keys = None;
        }
    }
}

/// The status dot: steady, with a soft ring breathing out from it while
/// the window has the focus (the window drawn 30 times a second for it).
/// Without the focus (a game in front, say) it's the dot alone, which asks
/// for no drawing: the ring kept a window that was on screen but not in use
/// drawing 60 times a second while clipping (the 33 ms asked of egui came
/// after 16, a frame's time taken off), 5-6% of a core more than with the
/// window minimized.
pub fn status_dot(painter: &egui::Painter, c: Pos2, color: Color32, time: f64) {
    let ctx = painter.ctx();
    if ctx.input(|i| i.viewport().focused) == Some(true) {
        let t = (time % 1.6 / 1.6) as f32;
        let ring = 4.0 + 6.0 * theme::ease_out(t);
        painter.circle_filled(c, ring, theme::fade(color, 0.35 * (1.0 - t)));
        ui_kit::repaint_after(ctx, Duration::from_millis(33));
    }
    painter.circle_filled(c, 4.0, color);
}

/// How a place streamed to is doing, in a few words: "Live 12:03",
/// "Live 12:03 · can't keep up" (frames were left out in the last few
/// seconds), "Connecting…", "Trying again in 8 s".
pub(crate) fn link_words(d: &capture::stream::DestinationStatus) -> String {
    use capture::stream::Link;
    match d.link {
        Link::Connecting { .. } => "Connecting…".into(),
        Link::Live { since } if d.dropped_at.is_some_and(|t| t.elapsed() < Duration::from_secs(5)) => {
            format!("Live {} · can't keep up", thumbs::format_duration(since.elapsed()))
        }
        Link::Live { since } => format!("Live {}", thumbs::format_duration(since.elapsed())),
        Link::Waiting { at, .. } => format!("Trying again in {} s", at.saturating_duration_since(Instant::now()).as_secs().max(1)),
        Link::Ended => "Ended".into(),
    }
}

/// One of the rail's items in `r`, as `id`: its glyph in a pill and its
/// label under it, lit while `hovered` and filled while `chosen`.
pub(crate) fn rail_cell(ui: &egui::Ui, r: Rect, id: egui::Id, glyph: &str, label: &str, hovered: bool, chosen: bool) {
    let p = theme::pal(ui);
    let hv = theme::toggle(ui.ctx(), id.with("hv"), hovered, theme::FAST);
    let sel = theme::toggle(ui.ctx(), id.with("on"), chosen, theme::NORMAL);
    let pill = Rect::from_center_size(Pos2::new(r.center().x, r.top() + 6.0 + 15.0), vec2(44.0, 30.0));
    let hover_fill = theme::fade(p.sel, hv * (1.0 - sel));
    ui.painter().rect_filled(pill, ui_kit::RADIUS, hover_fill);
    if sel > 0.0 {
        let fill = if p.dark { p.seg_on } else { Color32::WHITE };
        // Grows into place as it's chosen.
        let s = 0.8 + 0.2 * sel;
        let r2 = Rect::from_center_size(pill.center(), pill.size() * s);
        if !p.dark {
            ui.painter().rect_filled(r2.translate(vec2(0.0, 1.0)), ui_kit::RADIUS, theme::fade(Color32::from_black_alpha(30), sel));
        }
        ui.painter().rect_filled(r2, ui_kit::RADIUS, theme::fade(fill, sel));
    }
    let color = theme::mix(theme::mix(p.text3, p.text, hv), p.text, sel);
    ui.painter().text(pill.center(), Align2::CENTER_CENTER, glyph, FontId::new(20.0, theme::fill_family()), color);
    ui.painter().text(Pos2::new(r.center().x, pill.bottom() + 9.0), Align2::CENTER_CENTER, label, theme::font(theme::T_TINY, if chosen { W::Semibold } else { W::Medium }), color);
    if ui.memory(|m| m.has_focus(id)) {
        ui_kit::ring(ui.painter(), r, ui_kit::CARD_RADIUS);
    }
}

/// How far back a clip reaches, short: "last 1 hr", "last 1 min 30 sec". In
/// words, as a clock ("1:00:00") read as a timer standing still.
pub fn reach(secs: u32) -> String {
    let parts: Vec<String> = [(secs / 3600, "hr"), (secs / 60 % 60, "min"), (secs % 60, "sec")].into_iter().filter(|(n, _)| *n > 0).map(|(n, u)| format!("{n} {u}")).collect();
    if parts.is_empty() { "last 0 sec".into() } else { format!("last {}", parts.join(" ")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The status dot asks for the window to be drawn again (its ring
    /// breathing) 30 times a second while it has the focus, and not at all
    /// without it.
    #[test]
    fn the_dot_breathes_only_with_the_focus() {
        let ctx = egui::Context::default();
        let next_frame = |focused: Option<bool>| {
            let mut raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))), max_texture_side: Some(8192), ..Default::default() };
            raw.viewports.insert(egui::ViewportId::ROOT, egui::ViewportInfo { focused, ..Default::default() });
            let mut out = ctx.run_ui(raw, |ui| {
                if focused.is_some() {
                    status_dot(ui.painter(), Pos2::new(20.0, 20.0), Color32::RED, 0.4);
                }
            });
            out.textures_delta.clear();
            out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
        };
        // Settled first: a new context asks for frames of its own.
        for _ in 0..3 {
            next_frame(None);
        }
        assert_eq!(next_frame(Some(false)), Duration::MAX, "without the focus");
        let delay = next_frame(Some(true));
        assert!(delay >= Duration::from_millis(30) && delay <= Duration::from_millis(34), "with it: {delay:?}");
        assert_eq!(next_frame(Some(false)), Duration::MAX, "without it again");
    }
}
