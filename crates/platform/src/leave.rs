//! Quitting a program that lives in the background.
//!
//! Closing its window is not enough, as most of them only hide then. So a program is told what Windows tells everybody before the
//! computer is turned off, the one request each has to be ready for, and is ended if it is still there afterwards. One that has
//! something to ask, says no or is still busy is left alone.
use crate::util::{hwnd, id, process_path, reg_keys, reg_text, thread};
use crate::wins;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Left {
    Gone,
    /// It has something to ask, does not want to or is not done yet. With the window to look at, if there is one.
    Stays(Option<isize>),
    /// Windows does not allow it, as for programs that run as administrator.
    Denied,
}

/// How long a window may take to close.
const CLOSES: Duration = Duration::from_secs(3);
/// How long a program may go on after it has heard everything, and how long if it still writes to files.
const GOES: Duration = Duration::from_millis(2500);
const WRITES: Duration = Duration::from_secs(10);
/// How long it may take to answer, or to do what it does before it answers. Windows waits as long before it turns off.
const ANSWERS: Duration = Duration::from_secs(20);
/// A new window that stays that long is a question. Some only say for a moment that they are saving.
const ASKS: Duration = Duration::from_millis(700);
const STEP: Duration = Duration::from_millis(50);

/// Holding on to it also keeps its number from being given to another program.
struct Process(HANDLE);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}
impl Process {
    fn open(pid: u32) -> Result<Self> {
        unsafe { OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.map(Self)
    }
    fn gone(&self, wait: Duration) -> bool {
        unsafe { WaitForSingleObject(self.0, wait.as_millis() as u32) == WAIT_OBJECT_0 }
    }
    /// How much it has written so far.
    fn written(&self) -> u64 {
        let mut c = IO_COUNTERS::default();
        let _ = unsafe { GetProcessIoCounters(self.0, &mut c) };
        c.WriteTransferCount
    }
    fn end(&self) -> Left {
        let done = unsafe { TerminateProcess(self.0, 1) }.is_ok();
        match self.gone(if done { Duration::from_secs(2) } else { Duration::ZERO }) {
            true => Left::Gone,
            false if done => Left::Stays(None),
            false => Left::Denied,
        }
    }
}

/// Quit a program, which can take a while. `now`: without asking it.
pub fn quit(pid: u32, now: bool) -> Left {
    if pid == std::process::id() || wins::is_shell(pid) {
        return Left::Denied;
    }
    let p = match Process::open(pid) {
        Ok(p) => p,
        Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => return Left::Denied,
        Err(_) => return Left::Gone,
    };
    match if now { None } else { ask(pid, &p) } {
        Some(left) => left,
        None => p.end(),
    }
}

/// Looks for windows that were not there before.
struct Watch {
    pid: u32,
    known: Vec<HWND>,
    since: Option<Instant>,
}
impl Watch {
    fn new(pid: u32) -> Self {
        let known = wins::of(pid).into_iter().filter(|h| wins::answerable(*h)).collect();
        Self { pid, known, since: None }
    }
    fn fresh(&self) -> Option<HWND> {
        wins::of(self.pid).into_iter().find(|h| !self.known.contains(h) && wins::answerable(*h))
    }
    /// The same, once it has been there for long enough.
    fn question(&mut self) -> Option<HWND> {
        let h = self.fresh();
        match h {
            Some(_) if self.since.get_or_insert_with(Instant::now).elapsed() >= ASKS => h,
            Some(_) => None,
            None => {
                self.since = None;
                None
            }
        }
    }
}

fn browser(pid: u32) -> bool {
    const ALL: &str = r"Software\Clients\StartMenuInternet";
    let Some(exe) = process_path(pid).map(|p| p.to_lowercase()) else { return false };
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .any(|root| reg_keys(root, ALL).iter().any(|k| reg_text(root, &format!(r"{ALL}\{k}\shell\open\command"), "").is_some_and(|c| c.to_lowercase().contains(&exe))))
}

/// Whether the window has nothing against it. One that goes away over the question has not.
fn tell(h: isize, m: u32, sure: bool, wait: Duration) -> bool {
    let mut said = 0;
    let heard = unsafe { SendMessageTimeoutW(hwnd(h), m, WPARAM(sure as usize), LPARAM(ENDSESSION_CLOSEAPP as isize), SMTO_ERRORONEXIT, wait.as_millis() as u32, Some(&mut said)) };
    if heard.0 == 0 {
        !wins::exists(h)
    } else {
        said != 0 || m == WM_ENDSESSION
    }
}
/// Tell all windows of a program, on a thread of its own, because it may take its time or put a question meanwhile.
fn tell_all(pid: u32, m: u32) -> Receiver<bool> {
    let (tx, rx) = channel();
    let all: Vec<isize> = wins::of(pid).into_iter().map(id).collect();
    thread("farewell", move || {
        let no = all.iter().position(|h| !tell(*h, m, m == WM_ENDSESSION, ANSWERS));
        let unheard = tx.send(no.is_none()).is_err();
        if m == WM_QUERYENDSESSION && (no.is_some() || unheard) {
            // Those who were asked are told that nothing comes of it.
            for h in &all[..no.map_or(all.len(), |n| n + 1)] {
                tell(*h, WM_ENDSESSION, false, CLOSES);
            }
        }
    });
    rx
}

/// Ask it to go. `None`: it has nothing against it, but is still there.
fn ask(pid: u32, p: &Process) -> Option<Left> {
    let mut watch = Watch::new(pid);
    let had = !wins::of(pid).is_empty();
    let open = || wins::of(pid).into_iter().filter(|h| wins::has_button(*h)).collect::<Vec<_>>();
    let look = |h: HWND| Some(Left::Stays(Some(id(h))));
    if let Some(h) = watch.known.iter().find(|h| wins::is_modal(**h)) {
        // It is asking something already.
        return look(*h);
    }

    // Close its windows the way the user would, so that it can ask what to do with unsaved work. A browser with several of them would
    // remember only the last one closed, and knows how to keep them all when the session ends.
    let mut next = open();
    if next.len() > 1 && browser(pid) {
        next.clear();
    }
    let closed = !next.is_empty();
    while let Some(h) = next.first().copied() {
        wins::close(id(h));
        let start = Instant::now();
        loop {
            if p.gone(STEP) {
                return Some(Left::Gone);
            }
            if let Some(h) = watch.question() {
                return look(h);
            }
            match Some(h).filter(|h| wins::has_button(*h)).or_else(|| watch.fresh()) {
                None => break,
                // While it does not listen it is at work, such as saving.
                Some(h) if start.elapsed() >= CLOSES && (wins::answers(h) || start.elapsed() >= ANSWERS) => return look(h),
                _ => {}
            }
        }
        next = open();
    }
    if closed {
        // It may be on its way out by now, saving what it has. One that only hides goes on answering.
        let start = Instant::now();
        while start.elapsed() < WRITES {
            if p.gone(Duration::from_millis(300)) {
                return Some(Left::Gone);
            }
            if wins::of(pid).into_iter().any(wins::answers) {
                break;
            }
        }
    }

    let (start, said) = (Instant::now(), tell_all(pid, WM_QUERYENDSESSION));
    let yes = loop {
        if let Some(h) = watch.question() {
            return look(h);
        }
        match said.recv_timeout(STEP) {
            Ok(yes) => break yes,
            Err(RecvTimeoutError::Timeout) if start.elapsed() < ANSWERS && !p.gone(Duration::ZERO) => {}
            Err(_) => break false,
        }
    };
    if !yes {
        // One that ends in the middle of it has not refused.
        return Some(if p.gone(Duration::from_millis(500)) { Left::Gone } else { Left::Stays(watch.fresh().or_else(|| open().first().copied()).map(id)) });
    }
    let (start, done) = (Instant::now(), tell_all(pid, WM_ENDSESSION));
    while let Err(RecvTimeoutError::Timeout) = done.recv_timeout(STEP) {
        if p.gone(Duration::ZERO) {
            return Some(Left::Gone);
        }
        if start.elapsed() >= ANSWERS {
            return Some(Left::Stays(watch.fresh().map(id)));
        }
    }
    // Everybody has heard it. From here on Windows would end it at any time.
    let (start, mut written, mut wrote) = (Instant::now(), p.written(), Instant::now());
    while start.elapsed() < GOES || start.elapsed() < WRITES && wrote.elapsed() < ASKS {
        if p.gone(STEP) {
            return Some(Left::Gone);
        }
        let w = p.written();
        if w != written {
            (written, wrote) = (w, Instant::now());
        }
    }
    if let Some(h) = watch.fresh().or_else(|| wins::of(pid).into_iter().find(|h| wins::answerable(*h) && (wins::has_button(*h) || wins::is_owned(*h)))) {
        return look(h);
    }
    // Without its windows, or deaf, it is about to leave.
    while (had && wins::of(pid).is_empty()) || !wins::of(pid).into_iter().all(wins::answers) {
        if p.gone(Duration::from_millis(300)) {
            return Some(Left::Gone);
        }
        if start.elapsed() >= ANSWERS {
            return Some(Left::Stays(None));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Child, Command};
    use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
    use std::sync::OnceLock;
    use std::thread::sleep;
    use windows::core::{w, HSTRING};
    use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;

    const HOW: &str = "LIQUIDOWS_STAND_IN";
    static MODE: OnceLock<String> = OnceLock::new();
    static MAIN: AtomicIsize = AtomicIsize::new(0);

    unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        let mode = MODE.get().map_or("", |m| m.as_str());
        let main = id(h) == MAIN.load(Relaxed);
        unsafe {
            match (m, mode) {
                (WM_CLOSE, "hides") => drop(ShowWindow(h, SW_HIDE)),
                (WM_CLOSE, "asks" | "two") if main => drop(window("question", None, true)),
                (WM_DESTROY, "closes") => PostQuitMessage(0),
                (WM_QUERYENDSESSION, "refuses") => return LRESULT(0),
                (WM_ENDSESSION, "refuses") if w.0 == 0 => drop(SetWindowTextW(h, w!("told"))),
                (WM_QUERYENDSESSION, "leaves") => std::process::exit(7),
                (WM_QUERYENDSESSION, "saves") => {
                    sleep(Duration::from_secs(4));
                    PostQuitMessage(0);
                    return LRESULT(1);
                }
                (WM_ENDSESSION, "late") if w.0 != 0 => {
                    sleep(Duration::from_secs(5));
                    std::process::exit(7);
                }
                (WM_ENDSESSION, "obeys" | "hides") if w.0 != 0 && l.0 == 1 => std::process::exit(7),
                // Nobody has to clean up after a test that failed.
                (WM_TIMER, _) => std::process::exit(9),
                _ => return DefWindowProcW(h, m, w, l),
            }
        }
        LRESULT(0)
    }
    unsafe fn window(name: &str, owner: Option<HWND>, shown: bool) -> HWND {
        unsafe {
            let h = CreateWindowExW(Default::default(), w!("Stand in"), &HSTRING::from(name), WS_OVERLAPPEDWINDOW, -3000, -3000, 200, 100, owner, None, None, None).unwrap();
            if shown {
                let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            }
            h
        }
    }
    /// Not a test: the program that is asked to go, which is this one once more.
    #[test]
    fn stand_in() {
        let Ok(mode) = std::env::var(HOW) else { return };
        let mode = MODE.get_or_init(|| mode).as_str();
        unsafe {
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: w!("Stand in"), ..Default::default() });
            let h = window(if mode == "asking" { "hidden" } else { mode }, None, matches!(mode, "hides" | "asks" | "two" | "closes"));
            MAIN.store(id(h), Relaxed);
            match mode {
                "two" => drop(window("other", None, true)),
                "asking" => {
                    let _ = EnableWindow(h, false);
                    window(mode, Some(h), true);
                }
                _ => {}
            }
            SetTimer(Some(h), 1, 40_000, None);
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                DispatchMessageW(&m);
            }
        }
        // Whoever leaves in an orderly way may need longer than anybody who is told to.
        sleep(Duration::from_secs(4));
        std::process::exit(7);
    }

    struct Program(Child, isize);
    impl Drop for Program {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    impl Program {
        fn start(mode: &str) -> Self {
            let mut c = Command::new(std::env::current_exe().unwrap());
            c.args(["leave::tests::stand_in", "--exact"]).env(HOW, mode).stdout(std::process::Stdio::null());
            let mut p = Program(c.spawn().unwrap(), 0);
            let start = Instant::now();
            while p.1 == 0 {
                assert!(start.elapsed() < Duration::from_secs(20), "{mode} did not start");
                sleep(Duration::from_millis(100));
                p.1 = p.windows().into_iter().find(|h| wins::title(*h) == mode).unwrap_or(0);
            }
            sleep(Duration::from_millis(100));
            p
        }
        fn windows(&self) -> Vec<isize> {
            wins::of(self.0.id()).into_iter().map(id).collect()
        }
        fn quit(&self, now: bool) -> Left {
            quit(self.0.id(), now)
        }
        fn code(&mut self) -> Option<i32> {
            self.0.try_wait().unwrap().and_then(|c| c.code())
        }
    }
    fn goes_by_itself(mode: &str) {
        let mut p = Program::start(mode);
        assert_eq!((p.quit(false), p.code()), (Left::Gone, Some(7)), "{mode}");
        assert_eq!(p.quit(false), Left::Gone, "nobody there any more");
    }

    #[test]
    fn a_program_that_listens_goes_by_itself() {
        goes_by_itself("obeys");
        goes_by_itself("hides");
        goes_by_itself("leaves");
    }
    #[test]
    fn whoever_saves_is_given_time() {
        // While it closes, while it answers, and after it was told.
        std::thread::scope(|s| ["closes", "saves", "late"].map(|mode| s.spawn(move || goes_by_itself(mode))).map(|t| t.join().unwrap()));
    }
    #[test]
    fn one_that_does_not_listen_is_ended() {
        let mut p = Program::start("ignores");
        assert_eq!((p.quit(false), p.code()), (Left::Gone, Some(1)));
    }
    #[test]
    fn a_question_is_not_answered_for_the_user() {
        let mut p = Program::start("asks");
        let Left::Stays(Some(h)) = p.quit(false) else { panic!("it had a question") };
        assert_eq!((wins::title(h).as_str(), p.code()), ("question", None));
        assert_eq!((p.quit(true), p.code()), (Left::Gone, Some(1)), "asked for a second time");
    }
    #[test]
    fn a_question_that_was_there_before_counts_too() {
        let mut p = Program::start("asking");
        assert_eq!((p.quit(false), p.code()), (Left::Stays(Some(p.1)), None));
    }
    #[test]
    fn every_window_may_ask() {
        let mut p = Program::start("two");
        let Left::Stays(Some(h)) = p.quit(false) else { panic!("the second one had a question") };
        assert_eq!((wins::title(h).as_str(), p.code()), ("question", None));
        assert!(wins::exists(p.1) && p.windows().iter().all(|h| wins::title(*h) != "other"), "the other one has closed");
    }
    #[test]
    fn no_means_no() {
        let mut p = Program::start("refuses");
        assert_eq!((p.quit(false), p.code()), (Left::Stays(None), None));
        sleep(Duration::from_millis(300));
        assert_eq!(wins::title(p.1), "told", "and it learns that it may stay");
    }
    #[test]
    fn never_the_desktop_nor_itself() {
        assert_eq!(quit(std::process::id(), true), Left::Denied);
        assert_eq!(quit(wins::pid(unsafe { GetShellWindow() }), true), Left::Denied);
        assert_eq!(quit(0, true), Left::Denied);
    }
}
