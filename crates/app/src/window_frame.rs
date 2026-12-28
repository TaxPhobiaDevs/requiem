//! Windows: our window without its caption, still a real one.
//!
//! It keeps its styles, so Windows goes on drawing its shadow, border and
//! rounded corners, snapping it and animating it. Two answers change:
//! - `WM_NCCALCSIZE`, how much of the window is ours: the caption's part
//!   too. The borders at the sides and the bottom stay Windows'.
//! - `WM_NCHITTEST`, what's under the pointer: the top bar says where it can
//!   be dragged and where its maximise button is ([`Zones`], told each
//!   frame), which is all Windows needs for dragging, snapping, the snap
//!   layouts and the window's menu.
//!
//! winit knows nothing of it. It's asked for a window with a caption, as
//! without one it would also give up the borders, and it goes on adding the
//! caption's height to the sizes it works out: harmless when the window
//! opens, but each move to a display with another scale would make the
//! window taller, so there the size is the one Windows suggests.

use std::cell::Cell;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use egui::pos2;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect, RDW_INTERNALPAINT, RedrawWindow, ScreenToClient};
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TRACKMOUSEEVENT_FLAGS, TrackMouseEvent, VK_SPACE};
use windows::Win32::UI::Shell::{ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETAUTOHIDEBAREX, APPBARDATA, DefSubclassProc, SHAppBarMessage, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    EnableMenuItem, GWL_STYLE, GetCursorPos, GetSystemMenu, GetWindowLongW, HTCAPTION, HTCLIENT, HTMAXBUTTON, HTTOP, HTTOPLEFT, HTTOPRIGHT, MF_BYCOMMAND, MF_ENABLED, MF_GRAYED, PostMessageW,
    SC_CLOSE, SC_MAXIMIZE, SC_MINIMIZE, SC_MOVE, SC_RESTORE, SC_SIZE, SM_CXPADDEDBORDER, SM_CYSIZEFRAME, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SetMenuDefaultItem, SetWindowPos, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WINDOWPOS, WM_DPICHANGED, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCCALCSIZE, WM_NCHITTEST,
    WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_NCMOUSELEAVE, WM_NCMOUSEMOVE, WM_NCRBUTTONDOWN, WM_NCRBUTTONUP, WM_SYSCHAR, WM_SYSCOMMAND, WM_SYSKEYDOWN, WM_WINDOWPOSCHANGING,
    WS_CAPTION, WS_MAXIMIZE, WS_MINIMIZE, WS_THICKFRAME, WindowFromPoint,
};
use windows::core::BOOL;

use crate::topbar::{Hit, Zones};

/// `WM_MOUSELEAVE` (its constant is in a part of the API nothing else here
/// needs).
const WM_MOUSELEAVE: u32 = 0x02A3;

/// The top bar's parts, in the window's pixels, as last drawn.
static ZONES: Mutex<Zones> = Mutex::new(Zones::NONE);
/// The bar was pressed to drag the window: egui doesn't hear of it.
static PRESSED: AtomicBool = AtomicBool::new(false);
/// The pointer is over the maximise button, as egui was told.
static OVER_MAXIMIZE: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// Where Windows wants the window while it moves to a display with
    /// another scale.
    static SUGGESTED: Cell<Option<RECT>> = const { Cell::new(None) };
}

/// Take the caption away from our window, before it's first shown.
pub fn install(window: &impl HasWindowHandle) {
    let Some(hwnd) = hwnd(window) else { return };
    // SAFETY: our live top-level window, on its own thread (this one).
    unsafe {
        if !SetWindowSubclass(hwnd, Some(frame_proc), 2, 0).as_bool() {
            log::error!("window: its own title bar couldn't be put in place, so it has Windows' as well");
            return;
        }
        // Asked how much of it is ours again.
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

/// What the top bar has where, once a frame.
pub fn set_zones(zones: Zones) {
    *ZONES.lock().unwrap_or_else(|e| e.into_inner()) = zones;
}

/// Whether the bar was pressed to drag the window since last asked: open
/// menus close, as for any press outside them.
pub fn take_press() -> bool {
    PRESSED.swap(false, Ordering::Relaxed)
}

/// The window's border and its menu in the app's look. Runs every frame;
/// only tells Windows when it changed.
pub fn follow_look(window: &impl HasWindowHandle, dark: bool) {
    static DONE: AtomicIsize = AtomicIsize::new(-1);
    if DONE.load(Ordering::Relaxed) == isize::from(dark) {
        return;
    }
    let Some(hwnd) = hwnd(window) else { return };
    let flag = BOOL::from(dark);
    // SAFETY: `hwnd` is our live top-level window; the attribute takes a BOOL.
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &flag as *const _ as *const _, size_of::<BOOL>() as u32);
    }
    DONE.store(isize::from(dark), Ordering::Relaxed);
}

fn hwnd(window: &impl HasWindowHandle) -> Option<HWND> {
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::Win32(h) = handle.as_raw() else { return None };
    Some(HWND(h.hwnd.get() as *mut _))
}

/// Our window's messages, before winit sees them.
unsafe extern "system" fn frame_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
    // SAFETY: Windows calls this on the window's own thread, for the window
    // it was set on, with each message's own parameters.
    unsafe {
        let pass = || DefSubclassProc(hwnd, msg, wparam, lparam);
        match msg {
            WM_NCCALCSIZE => {
                // Either form of the message starts with the window's rect,
                // which comes back as our part of it. In fullscreen it has no
                // caption to take away.
                let rect = lparam.0 as *mut RECT;
                let whole = *rect;
                let answer = pass();
                let style = style(hwnd);
                if has(style, WS_CAPTION.0) && !has(style, WS_MINIMIZE.0) {
                    let ours = &mut *rect;
                    ours.top = whole.top;
                    if has(style, WS_MAXIMIZE.0) {
                        // A maximised window is bigger than the screen by
                        // its borders, the top one too.
                        ours.top += border(hwnd);
                        leave_taskbar(ours);
                    }
                    return LRESULT(0);
                }
                answer
            }
            WM_NCHITTEST => {
                let answer = pass();
                if answer.0 != HTCLIENT as isize {
                    return answer;
                }
                LRESULT(code(hit(hwnd, screen_point(lparam))) as isize)
            }
            WM_NCMOUSEMOVE => {
                // Windows takes the maximise button's place as its own, for
                // the snap layouts: egui is told of the pointer there as if
                // it were ours, so the button is drawn and works as the rest.
                if wparam.0 == HTMAXBUTTON as usize {
                    OVER_MAXIMIZE.store(true, Ordering::Relaxed);
                    DefSubclassProc(hwnd, WM_MOUSEMOVE, WPARAM(0), client_lparam(hwnd, lparam));
                    // After winit's own request, which can't hold here.
                    track_leave(hwnd, TME_LEAVE | TME_NONCLIENT);
                } else if OVER_MAXIMIZE.swap(false, Ordering::Relaxed) {
                    DefSubclassProc(hwnd, WM_MOUSELEAVE, WPARAM(0), LPARAM(0));
                }
                pass()
            }
            // winit asks to be told when the pointer leaves our part, and is
            // at once, on the maximise button.
            WM_MOUSELEAVE if under_pointer(hwnd) == Some(Hit::Maximize) => LRESULT(0),
            WM_NCMOUSELEAVE => {
                match under_pointer(hwnd) {
                    Some(Hit::Maximize) => {}
                    // On into the rest of the window: winit still takes the
                    // pointer as in it, so the leave is asked for here.
                    Some(Hit::Client) => {
                        if OVER_MAXIMIZE.swap(false, Ordering::Relaxed) {
                            track_leave(hwnd, TME_LEAVE);
                        }
                    }
                    _ => {
                        if OVER_MAXIMIZE.swap(false, Ordering::Relaxed) {
                            DefSubclassProc(hwnd, WM_MOUSELEAVE, WPARAM(0), LPARAM(0));
                        }
                    }
                }
                pass()
            }
            // Windows would draw a button of its own over ours.
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if wparam.0 == HTMAXBUTTON as usize => {
                DefSubclassProc(hwnd, WM_LBUTTONDOWN, WPARAM(0), client_lparam(hwnd, lparam));
                LRESULT(0)
            }
            WM_NCLBUTTONUP if wparam.0 == HTMAXBUTTON as usize => {
                DefSubclassProc(hwnd, WM_LBUTTONUP, WPARAM(0), client_lparam(hwnd, lparam));
                LRESULT(0)
            }
            WM_NCLBUTTONDOWN if wparam.0 == HTCAPTION as usize => {
                press(hwnd);
                pass()
            }
            WM_NCRBUTTONDOWN if on_bar(wparam) => {
                press(hwnd);
                LRESULT(0)
            }
            WM_NCRBUTTONUP if on_bar(wparam) => {
                show_menu(hwnd, screen_point(lparam));
                LRESULT(0)
            }
            // Alt+Space: winit keeps the character it opens the menu by.
            WM_SYSKEYDOWN if wparam.0 == VK_SPACE.0 as usize && has(style(hwnd), WS_CAPTION.0) => {
                let mut at = POINT::default();
                let _ = ClientToScreen(hwnd, &mut at);
                show_menu(hwnd, at);
                LRESULT(0)
            }
            WM_SYSCHAR if wparam.0 == VK_SPACE.0 as usize => LRESULT(0),
            WM_DPICHANGED => {
                SUGGESTED.set(Some(*(lparam.0 as *const RECT)));
                let answer = pass();
                SUGGESTED.set(None);
                answer
            }
            WM_WINDOWPOSCHANGING => {
                let to = &mut *(lparam.0 as *mut WINDOWPOS);
                if let Some(r) = SUGGESTED.get()
                    && !to.flags.contains(SWP_NOSIZE)
                    && !to.flags.contains(SWP_NOMOVE)
                {
                    (to.x, to.y, to.cx, to.cy) = (r.left, r.top, r.right - r.left, r.bottom - r.top);
                }
                pass()
            }
            _ => pass(),
        }
    }
}

fn code(hit: Hit) -> u32 {
    match hit {
        Hit::Client => HTCLIENT,
        Hit::Caption => HTCAPTION,
        Hit::Maximize => HTMAXBUTTON,
        Hit::Top => HTTOP,
        Hit::TopLeft => HTTOPLEFT,
        Hit::TopRight => HTTOPRIGHT,
    }
}

fn on_bar(wparam: WPARAM) -> bool {
    wparam.0 == HTCAPTION as usize || wparam.0 == HTMAXBUTTON as usize
}

fn style(hwnd: HWND) -> u32 {
    // SAFETY: reads a live window's style.
    unsafe { GetWindowLongW(hwnd, GWL_STYLE) as u32 }
}

fn has(style: u32, flag: u32) -> bool {
    style & flag == flag
}

/// What's at `at` (on the screen), which is in our part of the window.
fn hit(hwnd: HWND, mut at: POINT) -> Hit {
    let style = style(hwnd);
    let grip = (has(style, WS_THICKFRAME.0) && !has(style, WS_MAXIMIZE.0)).then(|| border(hwnd) as f32);
    // SAFETY: a live window and a point of ours.
    let _ = unsafe { ScreenToClient(hwnd, &mut at) };
    ZONES.lock().unwrap_or_else(|e| e.into_inner()).hit(pos2(at.x as f32, at.y as f32), grip)
}

/// What the pointer is over now, if that's our part of our window.
fn under_pointer(hwnd: HWND) -> Option<Hit> {
    let mut at = POINT::default();
    // SAFETY: a live window and points of ours.
    unsafe {
        GetCursorPos(&mut at).ok()?;
        if WindowFromPoint(at) != hwnd {
            return None;
        }
        let place = LPARAM(((at.y as u16 as u32) << 16 | at.x as u16 as u32) as isize);
        (DefSubclassProc(hwnd, WM_NCHITTEST, WPARAM(0), place).0 == HTCLIENT as isize).then(|| hit(hwnd, at))
    }
}

/// How thick the window's borders are at its display's scale.
fn border(hwnd: HWND) -> i32 {
    // SAFETY: plain questions about a live window.
    unsafe {
        let dpi = GetDpiForWindow(hwnd);
        GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
    }
}

/// Maximised over a taskbar that hides itself: a line is left on its edge
/// of the screen, for the pointer to bring it back.
fn leave_taskbar(ours: &mut RECT) {
    // SAFETY: both calls fill in structs of ours, whose sizes they're given.
    unsafe {
        let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(MonitorFromRect(ours, MONITOR_DEFAULTTONEAREST), &mut screen).as_bool() {
            return;
        }
        let hides = |edge: u32| {
            let mut bar = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, uEdge: edge, rc: screen.rcMonitor, ..Default::default() };
            SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &mut bar) != 0
        };
        const LINE: i32 = 2;
        if hides(ABE_BOTTOM) {
            ours.bottom -= LINE;
        } else if hides(ABE_TOP) {
            ours.top += LINE;
        } else if hides(ABE_LEFT) {
            ours.left += LINE;
        } else if hides(ABE_RIGHT) {
            ours.right -= LINE;
        }
    }
}

/// A mouse message's place on the screen (it can be negative).
fn screen_point(lparam: LPARAM) -> POINT {
    POINT { x: i32::from(lparam.0 as u16 as i16), y: i32::from((lparam.0 >> 16) as u16 as i16) }
}

/// A place on the screen as the messages for our part have it.
fn client_lparam(hwnd: HWND, lparam: LPARAM) -> LPARAM {
    let mut at = screen_point(lparam);
    // SAFETY: a live window and a point of ours.
    let _ = unsafe { ScreenToClient(hwnd, &mut at) };
    LPARAM(((at.y as u16 as u32) << 16 | at.x as u16 as u32) as isize)
}

fn track_leave(hwnd: HWND, flags: TRACKMOUSEEVENT_FLAGS) {
    let mut ask = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: flags, hwndTrack: hwnd, dwHoverTime: 0 };
    // SAFETY: a struct of ours, its size given.
    let _ = unsafe { TrackMouseEvent(&mut ask) };
}

/// The bar was pressed: said in the next frame, asked for now.
fn press(hwnd: HWND) {
    PRESSED.store(true, Ordering::Relaxed);
    // SAFETY: asks our live window for a paint, which the app draws on.
    let _ = unsafe { RedrawWindow(Some(hwnd), None, None, RDW_INTERNALPAINT) };
}

/// The window's own menu (Restore, Move, Size, Minimise, Maximise, Close),
/// at `at` on the screen.
fn show_menu(hwnd: HWND, at: POINT) {
    // SAFETY: a live window's own menu, on its thread.
    unsafe {
        let menu = GetSystemMenu(hwnd, false);
        if menu.is_invalid() {
            return;
        }
        let maximized = has(style(hwnd), WS_MAXIMIZE.0);
        for (item, on) in [(SC_RESTORE, maximized), (SC_MOVE, !maximized), (SC_SIZE, !maximized), (SC_MINIMIZE, true), (SC_MAXIMIZE, !maximized), (SC_CLOSE, true)] {
            let _ = EnableMenuItem(menu, item, MF_BYCOMMAND | if on { MF_ENABLED } else { MF_GRAYED });
        }
        let _ = SetMenuDefaultItem(menu, SC_CLOSE, 0);
        let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, None, hwnd, None).0;
        if chosen != 0 {
            let _ = PostMessageW(Some(hwnd), WM_SYSCOMMAND, WPARAM(chosen as usize), LPARAM(0));
        }
    }
}
