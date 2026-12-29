//! Calls that a program shows in a window of its own and Windows knows nothing about, as WhatsApp does. What is in the window is read
//! and pressed the way a screen reader does it. A thread looks after each such window for as long as it rings, and there is none otherwise.
//!
//! The window can make room for the pill meanwhile. It stays where it is and as it is, only nobody sees it: moved or closed, the program
//! might remember that, or take it for an answer.
use crate::util::{hwnd, process_path};
use crate::{wins, Post};
use liquidows_core::calls::{program, Part, Program, Ringing};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Rings {
        /// The id of the app.
        app: String,
        who: String,
        what: String,
        /// Whether it can be turned down.
        no: bool,
    },
    /// Taken, turned down, or the other one has given up.
    Over,
    /// A button was pressed and nothing came of it. The window is there again and in front.
    Stuck,
}
pub enum Cmd {
    /// Make room for the pill, or come back.
    Hide(bool),
    /// Take the call, or turn it down.
    Answer(bool),
    /// Come back, and to the front.
    Show,
}

/// Is this a window of a program that shows its calls by itself? Not yet, whether it is a call.
pub(crate) fn knows(h: HWND) -> bool {
    unsafe { GetAncestor(h, GA_ROOT) == h && process_path(wins::pid(h)).is_some_and(|p| program(&p).is_some()) }
}

/// Look after a window, until it no longer rings or nobody holds the other end any more. The last that is heard is `Over` or `Stuck`.
pub fn follow(h: isize, post: Post<(isize, News)>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    crate::util::thread("call", move || {
        let end = attend(h, &rx, &post).unwrap_or_else(|e| {
            eprintln!("call: {e}");
            News::Over
        });
        reveal(hwnd(h));
        post((h, end));
    });
    tx
}

const STEP: Duration = Duration::from_millis(50);

fn attend(h: isize, rx: &Receiver<Cmd>, post: &Post<(isize, News)>) -> Result<News> {
    let w = hwnd(h);
    let Some(p) = process_path(wins::pid(w)).and_then(|p| program(&p)) else { return Ok(News::Over) };
    // A call lies above everything else. The other windows of the program do not, and are left alone: they are web pages, and to read
    // one would make it work for blind users from then on, which takes a lot of memory.
    if !(0..40).any(|i| i > 0 && pause(STEP) || above(w)) {
        return Ok(News::Over);
    }
    let reader = Reader::new()?;
    let mut call = None;
    for _ in 0..100 {
        if !there(w) {
            return Ok(News::Over);
        }
        call = reader.read(w, p).ok().flatten();
        if call.is_some() {
            break;
        }
        pause(STEP);
    }
    let Some(mut call) = call else { return Ok(News::Over) };
    post((h, News::Rings { app: wins::app_id(h), who: call.is.who.clone(), what: call.is.what.clone(), no: call.no.is_some() }));
    let (mut hidden, mut missed) = (false, 0);
    loop {
        match rx.recv_timeout(Duration::from_millis(400)) {
            Ok(Cmd::Hide(on)) => {
                hidden = on;
                if !on {
                    reveal(w);
                }
            }
            Ok(Cmd::Show) => {
                hidden = false;
                reveal(w);
                wins::activate(h);
            }
            Ok(Cmd::Answer(yes)) => return Ok(answer(&reader, h, p, &call, yes)),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(News::Over),
        }
        if !there(w) {
            return Ok(News::Over);
        }
        // Again each time, as the program may do it over.
        if hidden {
            // Whoever is writing goes on writing, and nobody presses a button that cannot be seen.
            if wins::hand_down(w) {
                conceal(w);
            } else {
                reveal(w);
            }
        }
        match reader.read(w, p) {
            Ok(Some(c)) => (call, missed) = (c, 0),
            // Answered in the window, or on the phone. Once is not enough, as it may be drawing itself anew.
            Ok(None) if missed > 0 => return Ok(News::Over),
            Ok(None) => missed += 1,
            // It is busy.
            Err(_) => {}
        }
    }
}
fn answer(reader: &Reader, h: isize, p: &Program, call: &Call, yes: bool) -> News {
    let w = hwnd(h);
    // The call goes on in this window.
    if yes {
        reveal(w);
    }
    wins::let_forward();
    let button = if yes { Some(&call.yes) } else { call.no.as_ref() };
    if let Some(Err(e)) = button.map(press) {
        eprintln!("call: {e}");
    }
    for _ in 0..80 {
        pause(STEP);
        if !there(w) {
            return News::Over;
        }
        if matches!(reader.read(w, p), Ok(None)) {
            if yes {
                wins::activate(h);
            }
            return News::Over;
        }
    }
    reveal(w);
    wins::activate(h);
    News::Stuck
}

fn pause(t: Duration) -> bool {
    std::thread::sleep(t);
    false
}
fn style(w: HWND) -> WINDOW_EX_STYLE {
    WINDOW_EX_STYLE(unsafe { GetWindowLongW(w, GWL_EXSTYLE) } as u32)
}
fn there(w: HWND) -> bool {
    unsafe { IsWindowVisible(w).as_bool() }
}
fn above(w: HWND) -> bool {
    there(w) && style(w).contains(WS_EX_TOPMOST)
}

struct Call {
    is: Ringing,
    yes: IUIAutomationElement,
    no: Option<IUIAutomationElement>,
}
struct Reader {
    all: IUIAutomation,
    any: IUIAutomationCondition,
    wants: IUIAutomationCacheRequest,
}
impl Reader {
    fn new() -> Result<Reader> {
        unsafe {
            let all: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            // Whoever hangs is not waited for much longer than it rings anyway.
            if let Ok(a) = all.cast::<IUIAutomation2>() {
                let _ = a.SetConnectionTimeout(1500).and_then(|_| a.SetTransactionTimeout(3000));
            }
            let wants = all.CreateCacheRequest()?;
            for what in [UIA_ControlTypePropertyId, UIA_AutomationIdPropertyId, UIA_NamePropertyId] {
                wants.AddProperty(what)?;
            }
            Ok(Reader { any: all.CreateTrueCondition()?, wants, all })
        }
    }
    /// All parts at once, in one call to the program.
    fn read(&self, w: HWND, p: &Program) -> Result<Option<Call>> {
        unsafe {
            let list = self.all.ElementFromHandle(w)?.FindAllBuildCache(TreeScope_Descendants, &self.any, &self.wants)?;
            let mut parts = vec![];
            for i in 0..list.Length()? {
                let e = list.GetElement(i)?;
                parts.push(Part { button: e.CachedControlType()? == UIA_ButtonControlTypeId, id: e.CachedAutomationId()?.to_string(), name: e.CachedName()?.to_string() });
            }
            let Some(is) = p.ringing(&parts) else { return Ok(None) };
            let (yes, no) = (list.GetElement(is.yes as i32)?, is.no.and_then(|i| list.GetElement(i as i32).ok()));
            Ok(Some(Call { is, yes, no }))
        }
    }
}
fn press(e: &IUIAutomationElement) -> Result<()> {
    unsafe { e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?.Invoke() }
}

/// On every window that nobody sees because of us.
const MARK: PCWSTR = w!("Liquidows.Hidden");
const UNSEEN: WINDOW_EX_STYLE = WINDOW_EX_STYLE(WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0);

fn ours(w: HWND) -> bool {
    unsafe { !GetPropW(w, MARK).is_invalid() }
}
/// Clear as air, for the eye and for the mouse.
fn conceal(w: HWND) {
    let (ex, ours) = (style(w), ours(w));
    if ours && ex.contains(UNSEEN) || !ours && ex.contains(WS_EX_LAYERED) {
        return;
    }
    unsafe {
        if ours || SetPropW(w, MARK, Some(HANDLE(1 as _))).is_ok() {
            SetWindowLongW(w, GWL_EXSTYLE, (ex | UNSEEN).0 as i32);
            // Some will not have it. Then it stays as it was: what can be seen can be clicked.
            if !style(w).contains(UNSEEN) || SetLayeredWindowAttributes(w, COLORREF(0), 0, LWA_ALPHA).is_err() {
                reveal(w);
            }
        }
    }
}
fn reveal(w: HWND) {
    if ours(w) {
        unsafe {
            let _ = SetLayeredWindowAttributes(w, COLORREF(0), 255, LWA_ALPHA);
            SetWindowLongW(w, GWL_EXSTYLE, (style(w) & !UNSEEN).0 as i32);
            let _ = RemovePropW(w, MARK);
        }
    }
}
/// Show every window again that a copy of us has hidden, whichever it was.
pub fn put_back() {
    unsafe extern "system" fn each(w: HWND, _: LPARAM) -> BOOL {
        // Whoever hangs would hold us up. It is about to be ended anyway.
        if ours(w) && !unsafe { IsHungAppWindow(w) }.as_bool() {
            reveal(w);
        }
        true.into()
    }
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(0));
    }
}
