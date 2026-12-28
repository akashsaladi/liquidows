//! The control centre: tiles of clear liquid glass in the right corner of a screen, next to the bar.
//!
//! It draws itself, on a thread and in a window of its own, because glass that bends what is behind it
//! has to see the screen without itself. What a click means is up to whoever opened it. The thread stays
//! when it is closed, with all it needs on the graphics card, because making that takes longer than anybody wants to wait.
mod gpu;
mod jelly;
mod live;
mod model;
mod paint;
mod panes;
mod pour;

pub use jelly::{Jelly, Source};
pub use live::{shot, PACE};
pub use model::{Act, Foot, Model, Song, Tile};
pub use panes::{film, Pane, Panes, Ready, Seen};

use live::Do;
use model::{tile_at, HIGH, ROOM, UNIT, WIDE};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::SeqCst};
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
/// How far from the corner of the screen, in points.
pub const AWAY: f32 = 12.0;

const PEEK: u32 = WM_APP + 6;

/// How far around the block it comes from the glass may need to draw, in points.
const SPILL: f32 = 40.0;
/// The timer after which clicks beside the panel go to what is there.
const SETTLED: usize = 2;

/// The part of a screen it may use, which is all that the bar leaves, and in which corner of that it opens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// Left, top, right, bottom in pixels.
    pub free: [i32; 4],
    pub left: bool,
    pub low: bool,
    /// Pixels to a point.
    pub scale: f32,
    /// The block of the bar it runs out of and back into: left, top, right, bottom.
    pub from: Option<[i32; 4]>,
}
impl Place {
    /// Pixels to a unit. Smaller on a screen it would not fit.
    fn unit(&self) -> f32 {
        (self.scale * UNIT).min((self.free[3] - self.free[1]) as f32 / HIGH)
    }
    /// The panel with the room around it: left, top, right, bottom. The room for the shadow may reach over the edge.
    fn panel(&self) -> [i32; 4] {
        let s = self.unit();
        let gap = (AWAY * self.scale - ROOM * s) as i32;
        let [l, t, r, b] = self.free;
        let y = if self.low { b - (HIGH * s) as i32 - gap } else { t + gap };
        let x = if self.left { l + gap } else { r - (WIDE * s) as i32 - gap };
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
            let (x, y) = (if self.left { WIDE - d.x } else { d.x }, if self.low { HIGH - d.y } else { d.y });
            return (self.low || self.left).then_some(Source { x, y, ..d });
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
/// The window, if there is one or will be in a moment.
#[derive(Clone, Copy)]
struct Host {
    /// Which of all that ever were.
    turn: u32,
    /// Nothing while its thread is still on the way.
    window: isize,
    at: Place,
    /// To be shown as soon as it is there.
    open: bool,
}
static HOST: Mutex<Option<Host>> = Mutex::new(None);
/// The window that had the keyboard before.
static BEFORE: AtomicIsize = AtomicIsize::new(0);
/// Where the drops come from this time.
static SOURCE: Mutex<Option<Source>> = Mutex::new(None);
/// It has made room for one of the pages behind it.
static YIELDED: Mutex<Option<Instant>> = Mutex::new(None);
static SHOWN: AtomicBool = AtomicBool::new(false);
/// Windows has put the window on the screen, so a movement can begin.
static UP: AtomicBool = AtomicBool::new(false);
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
    h != 0 && unsafe { PostMessageW(Some(HWND(h as _)), m, WPARAM(0), LPARAM(0)).is_ok() }
}
/// The window that is there, whether it can be seen or not.
fn window() -> Option<isize> {
    lock(&HOST).map(|h| h.window).filter(|h| *h != 0)
}
/// Whether somebody looks at it, or will before long: then it has to know what is new.
pub fn alive() -> bool {
    lock(&HOST).is_some()
}
/// Who should have the keyboard when `front` gives it back: the window from before, if that is ours.
pub fn beyond(front: isize) -> isize {
    if window() == Some(front) {
        BEFORE.load(SeqCst)
    } else {
        front
    }
}

pub fn shown() -> bool {
    SHOWN.load(SeqCst)
}
pub(crate) fn up() -> bool {
    UP.load(SeqCst)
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
    if let Some(h) = window() {
        post(h, REDRAW);
    }
}
pub fn close() {
    if let Some(h) = &mut *lock(&HOST) {
        h.open = false;
        post(h.window, CLOSE);
    }
}
/// The screens are not what they were: whatever was made for them is of no use.
pub fn forget() {
    if let Some(h) = lock(&HOST).take() {
        SHOWN.store(false, SeqCst);
        post(h.window, WM_CLOSE);
    }
}
/// Open it there, or close it. `before` is the window that gets the keyboard back.
pub fn toggle(at: Place, before: isize, to: Post) {
    // The click that is to close it has already taken the focus away, and that closed it.
    if !shown() && lock(&CLOSED).is_some_and(|t| t.elapsed() < Duration::from_millis(400)) {
        return;
    }
    let mut host = lock(&HOST);
    if !shown() {
        *lock(&SOURCE) = at.source();
        BEFORE.store(before, SeqCst);
    }
    if let Some(h) = &mut *host {
        if h.window == 0 && h.at.does_for(&at) {
            // It is being made. Then it only has to know.
            h.open ^= true;
            return;
        }
        if (shown() || h.at.does_for(&at)) && post(h.window, TOGGLE) {
            return;
        }
        post(h.window, WM_CLOSE);
    }
    start(&mut host, at, to, true);
}
/// It may be opened there: have everything ready that takes time.
pub fn warm(at: Place, to: Post) {
    if shown() {
        return;
    }
    let mut host = lock(&HOST);
    if let Some(h) = &*host {
        if h.at.does_for(&at) && (h.window == 0 || unsafe { IsWindow(Some(HWND(h.window as _))).as_bool() }) {
            return;
        }
        post(h.window, WM_CLOSE);
    }
    start(&mut host, at, to, false);
}
/// The button is down on what opens it: look at the screen already, so that nothing is left to do once it is let go.
pub fn peek(at: Place, to: Post) {
    warm(at, to);
    if let Some(h) = window().filter(|_| !shown()) {
        post(h, PEEK);
    }
}
/// Takes the place of whatever was there.
fn start(host: &mut Option<Host>, at: Place, to: Post, open: bool) {
    static TURN: AtomicU32 = AtomicU32::new(0);
    let turn = TURN.fetch_add(1, SeqCst) + 1;
    *host = Some(Host { turn, window: 0, at, open });
    liquidows_platform::util::thread("control", move || {
        if let Err(e) = run(turn, at, to) {
            eprintln!("control centre: {e}");
            lock(&HOST).take_if(|h| h.turn == turn);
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
        let mut m = shared();
        (m.pressed, m.finger) = (None, None);
        drop(m);
        UP.store(false, SeqCst);
        // Showing a window takes Windows a while, so the first picture is made meanwhile. It waits for the window, or the
        // beginning of the movement would not be seen.
        draw(Do::Open);
        unsafe {
            let _ = SetWindowRgn(h, None, false);
            SetTimer(Some(h), SETTLED, 900, None);
            let _ = ShowWindow(h, SW_SHOW);
            UP.store(true, SeqCst);
            liquidows_platform::util::foreground(h);
        }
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
/// Nothing takes its place, so the keyboard goes back at once and does not wait for the glass to be gone.
fn leave(h: HWND) {
    hide(h, true);
    unsafe {
        let before = HWND(BEFORE.load(SeqCst) as _);
        if GetForegroundWindow() == h && IsWindow(Some(before)).as_bool() && IsWindowVisible(before).as_bool() {
            let _ = SetForegroundWindow(before);
        }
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
        Act::Outside => leave(h),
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
            TOGGLE if shown() => leave(h),
            TOGGLE => show(h),
            CLOSE => leave(h),
            REDRAW => draw(Do::Lay),
            PEEK => draw(Do::Peek),
            WENT => {
                // It may have been opened again in the meantime.
                if !shown() {
                    let _ = ShowWindow(h, SW_HIDE);
                }
            }
            WM_TIMER if wp.0 == SETTLED => {
                let _ = KillTimer(Some(h), SETTLED);
                if shown() {
                    let (x, y, w, t) = PANEL.get();
                    let _ = SetWindowRgn(h, Some(CreateRectRgn(x, y, x + w as i32, y + t as i32)), false);
                }
            }
            WM_ACTIVATE if wp.0 as u32 & 0xffff == WA_INACTIVE => hide(h, true),
            WM_KEYDOWN if wp.0 == VK_ESCAPE.0 as usize => leave(h),
            // On its way out it is only a picture.
            WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_RBUTTONUP if !shown() => {}
            WM_LBUTTONUP if !shown() => {
                HELD.set(None);
                let _ = ReleaseCapture();
            }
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
                let mine = lock(&HOST).take_if(|o| o.window == h.0 as isize);
                if mine.is_some() {
                    SHOWN.store(false, SeqCst);
                }
                PostQuitMessage(0);
            }
            _ => return DefWindowProcW(h, msg, wp, lp),
        }
    }
    LRESULT(0)
}

fn run(turn: u32, at: Place, to: Post) -> Result<()> {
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
        let open = match &mut *lock(&HOST) {
            Some(host) if host.turn == turn => {
                host.window = h.0 as isize;
                Some(host.open)
            }
            _ => None,
        };
        let Some(open) = open else {
            // Another one has taken its place before it was there.
            let _ = DestroyWindow(h);
            return Ok(());
        };
        let (tx, rx) = channel();
        DRAW.set(Some(tx));
        let me = h.0 as isize;
        let drawing = std::thread::spawn(move || {
            let r = live::run(HWND(me as _), scale, panel, (at.left, at.low), rx);
            if let Err(e) = &r {
                eprintln!("control centre: {e}");
                post(me, WM_CLOSE);
            }
        });
        if open {
            show(h);
        } else {
            draw(Do::Warm);
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
        draw(Do::End);
        DRAW.set(None);
        let _ = drawing.join();
        POST.set(None);
        // Unless the next one is showing it already.
        let host = lock(&HOST);
        if host.is_none() {
            shared().song = None;
        }
        drop(host);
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
        let at = |from| Place { free: [0, 60, 1920, 1080], left: false, low: false, scale: 1.25, from };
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
            let at = |low| Place { free: if low { [0, 0, 3840, 2040] } else { [0, 120, 3840, 2160] }, left: false, low, scale, from: None };
            let (up, down) = (at(false), at(true));
            let beside = |left| Place { free: if left { [120, 0, 3840, 2160] } else { [0, 0, 3720, 2160] }, left, low: true, scale, from: None };
            let room = (ROOM * up.unit()) as i32;
            let away = (AWAY * scale) as i32;
            let near = |a: i32, b: i32| assert!((a - b).abs() <= 2, "{a} {b}");
            near(up.panel()[1] + room, 120 + away);
            near(down.panel()[3] - room, 2040 - away);
            assert_eq!(up.panel()[0], down.panel()[0]);
            assert!(!up.does_for(&down));
            near(beside(true).panel()[0] + room, 120 + away);
            near(beside(false).panel()[2] - room, 3720 - away);
            near(beside(true).panel()[3] - room, 2160 - away);
            assert!(beside(true).source().unwrap().x < WIDE / 2.0);
            let s = down.source().unwrap();
            assert!(s.y > HIGH / 2.0 && s.y < HIGH, "without a block it comes out of the lower corner");
        }
    }
}
