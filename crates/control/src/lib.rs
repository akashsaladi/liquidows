//! The control centre: tiles of clear liquid glass in the right corner of a screen, next to the bar.
//!
//! It draws itself, on a thread and in a window of its own, because glass that bends what is behind it
//! has to see the screen without itself. What a click means is up to whoever opened it. Some time after it
//! was closed the thread ends and gives back everything it had on the graphics card.
mod gpu;
mod jelly;
mod live;
mod model;
mod paint;

pub use jelly::{Jelly, Source};
pub use live::{shot, PACE};
pub use model::{Act, Foot, Model, Song, Tile};

use live::Do;
use model::{tile_at, HIGH, ROOM, UNIT, WIDE};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use windows::core::{w, Result};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{CreateRectRgn, SetWindowRgn};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{HeapOptimizeResources, HeapSetInformation};
use windows::Win32::System::SystemServices::HEAP_OPTIMIZE_RESOURCES_INFORMATION;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// It has gone.
pub(crate) const WENT: u32 = WM_APP + 2;
const TOGGLE: u32 = WM_APP + 3;
const CLOSE: u32 = WM_APP + 4;
const REDRAW: u32 = WM_APP + 5;
const WARM: u32 = WM_APP + 6;
/// How far from the corner of the screen, in points.
pub const AWAY: f32 = 12.0;
/// How long the thread waits for the next time.
const LINGER: u32 = 20_000;

/// How far around the block it comes from the glass may need to draw, in points.
const SPILL: f32 = 40.0;
/// The timer after which clicks beside the panel go to what is there.
const SETTLED: usize = 2;

/// The part of a screen it may use: its right edge, top and bottom in pixels, and pixels to a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub right: i32,
    pub top: i32,
    pub bottom: i32,
    /// In the lower corner, because the bar is at the bottom.
    pub low: bool,
    pub scale: f32,
    /// The block of the bar it runs out of and back into: left, top, right, bottom.
    pub from: Option<[i32; 4]>,
}
impl Place {
    /// Pixels to a unit. Smaller on a screen it would not fit.
    fn unit(&self) -> f32 {
        (self.scale * UNIT).min((self.bottom - self.top) as f32 / HIGH)
    }
    /// The panel with the room around it: left, top, right, bottom. The room for the shadow may reach over the edge.
    fn panel(&self) -> [i32; 4] {
        let s = self.unit();
        let gap = (AWAY * self.scale - ROOM * s) as i32;
        let y = if self.low { self.bottom - (HIGH * s) as i32 - gap } else { self.top + gap };
        let x = self.right - (WIDE * s) as i32 - gap;
        [x, y, x + (WIDE * s) as i32, y + (HIGH * s) as i32]
    }
    /// All it draws on: the panel, the block and what lies between them.
    fn window(&self) -> [i32; 4] {
        let p = self.panel();
        let Some(f) = self.from else { return p };
        let spill = (SPILL * self.scale) as i32;
        [p[0].min(f[0] - spill), p[1].min(f[1] - spill), p[2].max(f[2] + spill), p[3].max(f[3] + spill)]
    }
    /// The block, seen from the corner of the panel.
    fn source(&self) -> Option<Source> {
        let (p, s) = (self.panel(), self.unit());
        let Some(f) = self.from else {
            // Out of the corner it is in.
            let d = Source::default();
            return self.low.then_some(Source { y: HIGH - d.y, ..d });
        };
        let mid = |a: i32, b: i32, o: i32| ((a + b) as f32 / 2.0 - o as f32) / s;
        Some(Source { x: mid(f[0], f[2], p[0]), y: mid(f[1], f[3], p[1]), hw: (f[2] - f[0]) as f32 / 2.0 / s, hh: (f[3] - f[1]) as f32 / 2.0 / s })
    }
    /// Whether a window made for the one does for the other: the block gets wider and narrower with what it says.
    fn does_for(&self, o: &Place) -> bool {
        let (a, b) = (self.window(), o.from.unwrap_or(self.panel()));
        self.panel() == o.panel() && self.scale == o.scale && a[0] <= b[0] && a[1] <= b[1] && a[2] >= b[2] && a[3] >= b[3]
    }
}
pub type Post = Arc<dyn Fn(Act) + Send + Sync>;

static MODEL: LazyLock<Mutex<Model>> = LazyLock::new(Default::default);
/// The window, if there is one, and where it is.
static HOST: Mutex<Option<(isize, Place)>> = Mutex::new(None);
/// Where the drops come from this time.
static SOURCE: Mutex<Option<Source>> = Mutex::new(None);
/// It has made room for one of the pages behind it.
static YIELDED: Mutex<Option<Instant>> = Mutex::new(None);
static SHOWN: AtomicBool = AtomicBool::new(false);
static CLOSED: Mutex<Option<Instant>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
pub(crate) fn shared() -> MutexGuard<'static, Model> {
    lock(&MODEL)
}
pub(crate) fn source() -> Option<Source> {
    *lock(&SOURCE)
}
/// Whether what opens now takes its place.
pub fn yielded() -> bool {
    lock(&YIELDED).is_some_and(|t| t.elapsed() < Duration::from_millis(500))
}
fn post(h: isize, m: u32) -> bool {
    unsafe { PostMessageW(Some(HWND(h as _)), m, WPARAM(0), LPARAM(0)).is_ok() }
}

pub fn shown() -> bool {
    SHOWN.load(SeqCst)
}
/// Change what it shows. A slider that is held knows better.
pub fn set(f: impl FnOnce(&mut Model)) {
    let mut m = shared();
    let (held, bright, volume) = (m.pressed, m.bright, m.volume);
    f(&mut m);
    match held {
        Some(Tile::Brightness) => m.bright = bright,
        Some(Tile::Volume) => m.volume = volume,
        _ => {}
    }
    drop(m);
    if let Some((h, _)) = *lock(&HOST) {
        post(h, REDRAW);
    }
}
pub fn close() {
    if let Some((h, _)) = *lock(&HOST) {
        post(h, CLOSE);
    }
}
/// Open it there, or close it.
pub fn toggle(at: Place, to: Post) {
    // The click that is to close it has already taken the focus away, and that closed it.
    if !shown() && lock(&CLOSED).is_some_and(|t| t.elapsed() < Duration::from_millis(400)) {
        return;
    }
    let host = *lock(&HOST);
    if let Some((h, place)) = host {
        if !shown() {
            *lock(&SOURCE) = at.source();
        }
        if (shown() || place.does_for(&at)) && post(h, TOGGLE) {
            return;
        }
        post(h, WM_CLOSE);
    }
    *lock(&SOURCE) = at.source();
    start(at, to, true);
}
/// It may be opened there in a moment: have everything ready that takes time. Forgotten again if nobody does.
pub fn warm(at: Place, to: Post) {
    if shown() {
        return;
    }
    let host = *lock(&HOST);
    if let Some((h, place)) = host {
        if place.does_for(&at) && post(h, WARM) {
            return;
        }
        post(h, WM_CLOSE);
    }
    start(at, to, false);
}
fn start(at: Place, to: Post, open: bool) {
    liquidows_platform::util::thread("control", move || {
        if let Err(e) = run(at, to, open) {
            eprintln!("control centre: {e}");
        }
    });
}

thread_local! {
    static DRAW: RefCell<Option<Sender<Do>>> = const { RefCell::new(None) };
    static POST: RefCell<Option<Post>> = const { RefCell::new(None) };
    /// Pixels to a unit.
    static SCALE: Cell<f32> = const { Cell::new(1.0) };
    /// The panel inside the window.
    static PANEL: Cell<(i32, i32, u32, u32)> = const { Cell::new((0, 0, 0, 0)) };
    /// The slider that is held.
    static HELD: Cell<Option<Tile>> = const { Cell::new(None) };
}
fn draw(d: Do) {
    DRAW.with_borrow(|t| t.as_ref().map(|t| t.send(d)));
}
fn tell(a: Act) {
    let to = POST.with_borrow(|p| p.clone());
    if let Some(p) = to {
        p(a);
    }
}

fn show(h: HWND) {
    if !SHOWN.swap(true, SeqCst) {
        unsafe {
            let _ = KillTimer(Some(h), 1);
            let _ = SetWindowRgn(h, None, false);
            SetTimer(Some(h), SETTLED, 900, None);
            // There is nothing in it yet. Showing a window takes Windows a while, and must not eat up the beginning of the movement.
            let _ = ShowWindow(h, SW_SHOW);
            let _ = SetForegroundWindow(h);
        }
        draw(Do::Open);
    }
}
/// `home`: back into the block. Otherwise something is about to take its place.
fn hide(h: HWND, home: bool) {
    HELD.set(None);
    if SHOWN.swap(false, SeqCst) {
        let mut m = shared();
        (m.pressed, m.finger) = (None, None);
        drop(m);
        *lock(&CLOSED) = Some(Instant::now());
        *lock(&YIELDED) = (!home).then(Instant::now);
        unsafe {
            let _ = KillTimer(Some(h), SETTLED);
            let _ = SetWindowRgn(h, None, false);
        }
        draw(Do::Close(home));
    }
}
fn slide(t: Tile, to: f32) {
    let mut m = shared();
    if t == Tile::Volume {
        (m.volume, m.muted) = (to, false);
    } else if let Some(b) = &mut m.bright {
        b.1 = to;
    }
    drop(m);
    tell(Act::Slide(t, to));
}
fn act(h: HWND, a: Act) {
    match a {
        Act::Nothing | Act::Slide(..) => {}
        Act::Outside => hide(h, true),
        Act::WifiPower | Act::Prev | Act::Play | Act::Next | Act::Mute | Act::Tile(Tile::Bluetooth | Tile::Dark | Tile::Focus | Tile::Microphone | Tile::Saver | Tile::Quiet) => tell(a),
        // Everything else opens something.
        Act::SoundDevice | Act::Devices | Act::Icon(_) | Act::IconMenu(_) | Act::Foot(_) | Act::Tile(_) => {
            hide(h, !matches!(a, Act::SoundDevice | Act::Devices | Act::Foot(Foot::Battery) | Act::Tile(Tile::Wifi | Tile::Background)));
            tell(a);
        }
    }
}

extern "system" fn on(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let point = || {
        let (s, p) = (SCALE.get(), PANEL.get());
        (((lp.0 as i16) as i32 - p.0) as f32 / s, (((lp.0 >> 16) as i16) as i32 - p.1) as f32 / s)
    };
    unsafe {
        match msg {
            TOGGLE if shown() => hide(h, true),
            TOGGLE => show(h),
            CLOSE => hide(h, true),
            REDRAW => draw(Do::Lay),
            WARM if !shown() => {
                SetTimer(Some(h), 1, LINGER, None);
            }
            WENT => {
                // It may have been opened again in the meantime.
                if !shown() {
                    let _ = ShowWindow(h, SW_HIDE);
                    SetTimer(Some(h), 1, LINGER, None);
                }
            }
            WM_TIMER if wp.0 == SETTLED => {
                let _ = KillTimer(Some(h), SETTLED);
                if shown() {
                    let (x, y, w, t) = PANEL.get();
                    let _ = SetWindowRgn(h, Some(CreateRectRgn(x, y, x + w as i32, y + t as i32)), false);
                }
            }
            WM_TIMER => {
                if !shown() {
                    let _ = DestroyWindow(h);
                }
            }
            WM_ACTIVATE if wp.0 as u32 & 0xffff == WA_INACTIVE => hide(h, true),
            WM_KEYDOWN if wp.0 == VK_ESCAPE.0 as usize => hide(h, true),
            WM_LBUTTONDOWN => {
                let (x, y) = point();
                SetCapture(h);
                let a = shared().hit(x, y);
                {
                    let mut m = shared();
                    (m.pressed, m.finger) = (tile_at(x, y), Some((x, y)));
                }
                if let Act::Slide(t, v) = a {
                    HELD.set(Some(t));
                    slide(t, v);
                }
                draw(Do::Lay);
            }
            WM_MOUSEMOVE => {
                let (x, y) = point();
                let mut m = shared();
                if m.pressed.is_some() {
                    m.finger = Some((x, y));
                    drop(m);
                    if let Some(t) = HELD.get() {
                        slide(t, Model::drag(t, x));
                    }
                    draw(Do::Lay);
                }
            }
            WM_LBUTTONUP => {
                let (x, y) = point();
                let (a, was) = {
                    let mut m = shared();
                    m.finger = Some((x, y));
                    (m.hit(x, y), m.pressed.take())
                };
                let held = HELD.take().is_some();
                let _ = ReleaseCapture();
                draw(Do::Lay);
                // Only where the button also went down.
                if !held && was == tile_at(x, y) {
                    act(h, a);
                }
            }
            WM_RBUTTONUP => {
                let (x, y) = point();
                let a = shared().hit(x, y);
                if let Act::Icon(i) = a {
                    act(h, Act::IconMenu(i));
                }
            }
            WM_CLOSE => drop(DestroyWindow(h)),
            WM_DESTROY => {
                let mut host = lock(&HOST);
                if host.is_some_and(|o| o.0 == h.0 as isize) {
                    *host = None;
                    SHOWN.store(false, SeqCst);
                }
                PostQuitMessage(0);
            }
            _ => return DefWindowProcW(h, msg, wp, lp),
        }
    }
    LRESULT(0)
}

fn run(at: Place, to: Post, open: bool) -> Result<()> {
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let class = w!("LiquidowsControl");
        let inst = GetModuleHandleW(None)?;
        // Fails from the second time on, because it is there already.
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(on), hInstance: inst.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() });
        let (scale, p, all) = (at.unit(), at.panel(), at.window());
        let panel = (p[0] - all[0], p[1] - all[1], (p[2] - p[0]) as u32, (p[3] - p[1]) as u32);
        SCALE.set(scale);
        PANEL.set(panel);
        POST.set(Some(to));
        let h = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class,
            w!("Control centre"),
            WS_POPUP,
            all[0],
            all[1],
            all[2] - all[0],
            all[3] - all[1],
            None,
            None,
            Some(inst.into()),
            None,
        )?;
        // Otherwise the glass would see itself.
        let _ = SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE);
        *lock(&HOST) = Some((h.0 as isize, at));
        let (tx, rx) = channel();
        DRAW.set(Some(tx));
        let me = h.0 as isize;
        let drawing = std::thread::spawn(move || {
            let r = live::run(HWND(me as _), scale, panel, at.low, rx);
            if let Err(e) = &r {
                eprintln!("control centre: {e}");
                post(me, WM_CLOSE);
            }
        });
        if open {
            show(h);
        } else {
            draw(Do::Warm);
            SetTimer(Some(h), 1, LINGER, None);
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
        draw(Do::End);
        DRAW.set(None);
        let _ = drawing.join();
        POST.set(None);
        shared().song = None;
        // What was given back is still held by the heaps of this process; let them pass it on to Windows.
        let all = HEAP_OPTIMIZE_RESOURCES_INFORMATION { Version: 1, Flags: 0 };
        let _ = HeapSetInformation(None, HeapOptimizeResources, Some(&all as *const _ as _), size_of_val(&all));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_window_holds_the_panel_and_the_block() {
        let at = |from| Place { right: 1920, top: 60, bottom: 1080, low: false, scale: 1.25, from };
        let alone = at(None);
        assert_eq!(alone.window(), alone.panel());
        assert_eq!(alone.source(), None);
        // Above it on the left, and at the bottom of the screen.
        for f in [[1200, 6, 1450, 58], [1500, 1020, 1800, 1072]] {
            let p = at(Some(f));
            let (w, q) = (p.window(), p.panel());
            for r in [f, q] {
                assert!(w[0] <= r[0] && w[1] <= r[1] && w[2] >= r[2] && w[3] >= r[3], "{w:?} {r:?}");
            }
            let s = p.source().unwrap();
            assert!((s.x * p.unit() + q[0] as f32 - (f[0] + f[2]) as f32 / 2.0).abs() < 0.01);
            assert!((s.hh * 2.0 * p.unit() - 52.0).abs() < 0.01);
            assert!(p.does_for(&at(Some([f[0] - 10, f[1], f[2] + 8, f[3]]))), "a longer clock needs no new window");
            assert!(!p.does_for(&at(Some([200, 6, 400, 58]))));
        }
    }
    #[test]
    fn it_opens_in_the_corner_next_to_the_bar() {
        for scale in [1.0, 1.25, 2.0] {
            let at = |low| Place { right: 3840, top: if low { 0 } else { 120 }, bottom: if low { 2040 } else { 2160 }, low, scale, from: None };
            let (up, down) = (at(false), at(true));
            let room = (ROOM * up.unit()) as i32;
            let away = (AWAY * scale) as i32;
            let near = |a: i32, b: i32| assert!((a - b).abs() <= 2, "{a} {b}");
            near(up.panel()[1] + room, 120 + away);
            near(down.panel()[3] - room, 2040 - away);
            assert_eq!(up.panel()[0], down.panel()[0]);
            assert!(!up.does_for(&down));
            let s = down.source().unwrap();
            assert!(s.y > HIGH / 2.0 && s.y < HIGH, "without a block it comes out of the lower corner");
        }
    }
}
