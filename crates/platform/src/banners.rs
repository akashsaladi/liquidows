//! Keeping the banners of Windows and their sounds away while the pill shows notifications.
//!
//! Windows can be quiet for a while without anybody having asked for do not disturb: during a game, or a film. This is
//! the same, set by us. It is not written to the disk, so it ends with the session at the latest, and the user's own do not
//! disturb stays as it is. Notifications go on arriving, only without a banner. Microsoft does not document it.
use crate::util::{data_dir, take};
use crate::Post;
use liquidows_core::banners::{step, Hush, Lets, Quiet, Step};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::TypedEventHandler;
use windows::Win32::System::Com::*;
use windows::UI::Notifications::{ToastNotificationManager, ToastNotificationManagerForUser};

const QUIET_HOURS: GUID = GUID::from_u128(0xf53321fa_34f8_4b7f_b9a3_361877cb94cf);
const MOST: PCWSTR = w!("Microsoft.QuietHoursProfile.PriorityOnly");
const ALL: PCWSTR = w!("Microsoft.QuietHoursProfile.AlarmsOnly");
/// Windows numbers its reasons for being quiet and takes no others. This is the hour after a new version of Windows was set up, which
/// hardly ever is, so we know ours by it. Windows gives way to a reason of its own that is stricter or less strict, but not to one
/// that is just as strict: when ours ends, that one has ended too. So ours is not given up for a moment without need.
const REASON: i32 = 6;

/// Only what is in front of the last one we need. The order was read from the program itself and is the same since 2018; of what follows, one
/// call ends the service.
#[interface("6bff4732-81ec-4ffb-ae67-b6c1bc29631f")]
unsafe trait IQuietHoursSettings: IUnknown {
    fn user(&self, id: *mut PWSTR) -> HRESULT;
    fn set_user(&self, id: PCWSTR) -> HRESULT;
    fn profile(&self, id: PCWSTR, out: *mut Option<IQuietHoursProfile>) -> HRESULT;
    fn profiles(&self, count: *mut u32, out: *mut *mut core::ffi::c_void) -> HRESULT;
    fn name(&self, id: PCWSTR, name: *mut PWSTR) -> HRESULT;
    fn moments(&self, out: *mut Option<IQuietMomentsManager>) -> HRESULT;
    fn off(&self, id: *mut PWSTR) -> HRESULT;
    fn moment(&self, id: *mut PWSTR) -> HRESULT;
    fn set_moment(&self, reason: i32, id: PCWSTR) -> HRESULT;
}
#[interface("b0217783-87b7-422c-b902-5c148c14f150")]
unsafe trait IQuietMomentsManager: IUnknown {
    fn reasons(&self, count: *mut u32, out: *mut *mut i32) -> HRESULT;
    fn get(&self, reason: i32, out: *mut *mut core::ffi::c_void) -> HRESULT;
    fn end(&self) -> HRESULT;
    fn reason(&self, out: *mut i32) -> HRESULT;
}
#[interface("e813fe81-62b6-417d-b951-9d2e08486ac1")]
unsafe trait IQuietHoursProfile: IUnknown {
    fn name(&self, name: *mut PWSTR) -> HRESULT;
    fn id(&self, id: *mut PWSTR) -> HRESULT;
    fn setting(&self, which: i32, value: *mut i32) -> HRESULT;
    fn set_setting(&self, which: i32, value: i32) -> HRESULT;
    fn customizable(&self, yes: *mut BOOL) -> HRESULT;
    fn contacts(&self, count: *mut u32, out: *mut *mut PWSTR) -> HRESULT;
    fn add_contact(&self, contact: PCWSTR) -> HRESULT;
    fn remove_contact(&self, contact: PCWSTR) -> HRESULT;
    fn apps(&self, count: *mut u32, out: *mut *mut PWSTR) -> HRESULT;
}

/// Lives in a service of Windows, which may start again at any time. So it is asked for anew each time.
struct Service(IQuietHoursSettings);
impl Service {
    fn new() -> Result<Service> {
        unsafe { CoCreateInstance(&QUIET_HOURS, None, CLSCTX_LOCAL_SERVER).map(Service) }
    }
    fn read(&self, f: impl FnOnce(&IQuietHoursSettings, *mut PWSTR) -> HRESULT) -> Result<Option<Hush>> {
        let mut p = PWSTR::null();
        f(&self.0, &mut p).ok()?;
        Ok(if p.is_null() { None } else { Hush::read(&take(p)) })
    }
    fn user(&self) -> Result<Option<Hush>> {
        self.read(|q, p| unsafe { q.user(p) })
    }
    /// What holds for the moment, and whether it is ours.
    fn now(&self) -> Result<(Option<Hush>, bool)> {
        let now = self.read(|q, p| unsafe { q.moment(p) })?;
        let (mut m, mut reason) = (None, 0);
        unsafe {
            self.0.moments(&mut m).ok()?;
            m.ok_or_else(Error::empty)?.reason(&mut reason).ok()?;
        }
        Ok((now, now.is_some() && reason == REASON))
    }
    fn set(&self, h: Option<Hush>) -> Result<()> {
        let id = match h {
            Some(Hush::Most) => MOST,
            Some(Hush::All) => ALL,
            None => w!(""),
        };
        unsafe { self.0.set_moment(REASON, id).ok() }
    }
    /// What the user lets through even then.
    fn lets(&self) -> Result<Lets> {
        unsafe {
            let mut p = None;
            self.0.profile(MOST, &mut p).ok()?;
            let p = p.ok_or_else(Error::empty)?;
            let on = |which| {
                let mut v = 0;
                p.setting(which, &mut v).ok().map(|_| v != 0)
            };
            let (mut n, mut list) = (0u32, std::ptr::null_mut::<PWSTR>());
            p.apps(&mut n, &mut list).ok()?;
            // One whose banners are switched off is not shown either way.
            let shown = |a: &String| crate::notify::has_banner(a);
            let apps = if list.is_null() { vec![] } else { (0..n as usize).map(|i| *list.add(i)).filter(|a| !a.is_null()).map(take).filter(shown).collect() };
            CoTaskMemFree(Some(list as _));
            Ok(Lets { calls: on(0)?, texts: on(1)?, reminders: on(2)?, apps })
        }
    }
}

/// Who has it, as long as Windows is quiet for us: the number of the process.
fn note() -> PathBuf {
    data_dir().join("banners.txt")
}
fn owner() -> Option<u32> {
    std::fs::read_to_string(note()).ok().map(|t| t.trim().parse().unwrap_or(0))
}
fn lives(pid: u32) -> bool {
    pid == std::process::id() || crate::util::process_path(pid).is_some_and(|p| p.to_lowercase().contains(r"\liquidows."))
}
fn sign() -> Result<()> {
    Ok(liquidows_core::store::write_atomic(&note(), std::process::id().to_string().as_bytes())?)
}

enum Cmd {
    Want(Option<Hush>),
    /// Something may have changed.
    Look,
    Done(Sender<()>),
}
static WORKER: Mutex<Option<Sender<Cmd>>> = Mutex::new(None);
static REFUSED: AtomicBool = AtomicBool::new(false);

fn tell(c: Cmd) -> bool {
    WORKER.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|w| w.send(c).is_ok())
}
/// Windows would not have it. Then it shows its banners, and the user can only switch them off there.
pub fn refused() -> bool {
    REFUSED.load(SeqCst)
}
/// `post` hears how quiet Windows is while something is wanted of it, whoever made it so.
pub fn start(post: Post<Quiet>) {
    let (tx, rx) = channel();
    let changed = Mutex::new(tx.clone());
    *WORKER.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
    crate::util::thread("banners", move || {
        // A game or a film has ended, or somebody has pressed the bell.
        let heard = TypedEventHandler::<ToastNotificationManagerForUser, IInspectable>::new(move |_, _| {
            let _ = changed.lock().unwrap_or_else(|e| e.into_inner()).send(Cmd::Look);
            Ok(())
        });
        let windows = ToastNotificationManager::GetDefault();
        if let Err(e) = windows.as_ref().map_err(Clone::clone).and_then(|w| w.NotificationModeChanged(&heard)) {
            eprintln!("changes of do not disturb: {e}");
        }
        work(rx, &post);
    });
}
pub fn want(h: Option<Hush>) {
    tell(Cmd::Want(h));
}
/// In case a change was not told.
pub fn look() {
    tell(Cmd::Look);
}
/// Windows may show them again. Waits for that, but not for longer.
pub fn give_back(time: Duration) {
    want(None);
    let (tx, rx) = channel();
    if !time.is_zero() && tell(Cmd::Done(tx)) {
        let _ = rx.recv_timeout(time);
    }
}

/// More often than that in ten seconds means that somebody else wants it otherwise. Then they have it, until the next look.
const OFTEN: usize = 6;

#[derive(Default)]
struct Worker {
    want: Option<Hush>,
    /// We have made it quiet, and nobody has asked us to stop.
    set: bool,
    /// Somebody has taken it back by hand, so it stays like that until something else is wanted.
    taken: bool,
    sets: Vec<Instant>,
}
fn work(rx: Receiver<Cmd>, post: &Post<Quiet>) {
    let mut w = Worker::default();
    let (mut told, mut fails) = (Quiet::default(), 0);
    loop {
        // What Windows did not take, it may take a little later.
        let c = if (1..4).contains(&fails) { rx.recv_timeout(Duration::from_secs(5)) } else { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) };
        match c {
            Ok(Cmd::Want(h)) => {
                w.taken &= h == w.want;
                w.want = h;
            }
            Ok(Cmd::Look) | Err(RecvTimeoutError::Timeout) => {}
            Ok(Cmd::Done(tx)) => {
                let _ = tx.send(());
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
        // Nobody wants anything and nothing of ours is left: no reason to ask.
        let r = if w.want.is_none() && !w.set { Ok(Quiet::default()) } else { w.settle() };
        if let Err(e) = &r {
            eprintln!("banners of Windows: {e}");
        }
        REFUSED.store(r.is_err(), SeqCst);
        fails = if r.is_err() { fails + 1 } else { 0 };
        let now = r.ok().filter(|_| w.want.is_some()).unwrap_or_default();
        if now != told {
            told = now.clone();
            post(now);
        }
    }
}
impl Worker {
    /// Do what is due, and say how quiet Windows is then.
    fn settle(&mut self) -> Result<Quiet> {
        let s = Service::new()?;
        let (user, (now, ours)) = (s.user()?, s.now()?);
        if self.set && !ours && owner().is_none() {
            (self.taken, self.set) = (true, false);
        }
        self.sets.retain(|t| t.elapsed() < Duration::from_secs(10));
        let hush = match step(self.want.filter(|_| !self.taken), user, now, ours) {
            Step::Set(h) if self.sets.len() < OFTEN => {
                // Written down first: whatever happens to us now, somebody knows whose it was.
                sign()?;
                s.set(Some(h))?;
                self.set = true;
                self.sets.push(Instant::now());
                Some(h)
            }
            Step::Clear => {
                s.set(None)?;
                user
            }
            Step::Set(_) | Step::Nothing => {
                // Left behind by a copy that is no more.
                if ours && !owner().is_some_and(lives) {
                    sign()?;
                    self.set = true;
                }
                now.or(user)
            }
        };
        if self.want.is_none() {
            self.set = false;
            // Another copy may have it by now.
            if owner() == Some(std::process::id()) {
                let _ = std::fs::remove_file(note());
            }
        }
        let anyway = if ours { user } else { now.or(user) };
        let lets = if [hush, anyway].contains(&Some(Hush::Most)) { s.lets().unwrap_or_default() } else { Lets::default() };
        Ok(Quiet { hush, anyway, lets })
    }
}

/// For whom Windows is to be loud again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Whose {
    /// Of this process, which has ended.
    Of(u32),
    /// Of one that is no longer there.
    Nobody,
    /// Whoever has it, and also when nobody has written it down.
    Anybody,
}
fn is_due(whose: Whose, owner: Option<u32>, lives: impl FnOnce(u32) -> bool) -> bool {
    match whose {
        Whose::Of(pid) => owner == Some(pid),
        Whose::Nobody => owner.is_some_and(|o| !lives(o)),
        Whose::Anybody => true,
    }
}
/// Undo what a copy has left behind that can no longer do it. From any process. `false` if it is still to be done.
pub fn restore(whose: Whose) -> bool {
    let was = owner();
    if !is_due(whose, was, lives) {
        return true;
    }
    let forget = move || {
        // The next copy may have made it its own in the meantime.
        if owner() == was {
            let _ = std::fs::remove_file(note());
        }
    };
    // A copy that still runs sees by that that it was meant to end.
    if whose == Whose::Anybody {
        forget();
    }
    let (tx, rx) = channel();
    crate::util::thread("banners", move || {
        let clear = || {
            let s = Service::new()?;
            if s.now()?.1 {
                s.set(None)?;
            }
            Result::Ok(())
        };
        let _ = tx.send(clear().is_ok());
    });
    let done = rx.recv_timeout(Duration::from_secs(3)).unwrap_or(false);
    if done {
        forget();
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_left_behind_is_undone() {
        let alive = |pid| pid == 7;
        assert!(is_due(Whose::Of(7), Some(7), alive) && !is_due(Whose::Of(7), Some(8), alive), "the next copy has made it its own");
        assert!(is_due(Whose::Nobody, Some(8), alive) && !is_due(Whose::Nobody, Some(7), alive));
        assert!(!is_due(Whose::Nobody, None, alive) && !is_due(Whose::Of(7), None, alive) && is_due(Whose::Anybody, None, alive));
    }
    #[test]
    #[ignore = "makes Windows quiet for a moment"]
    fn windows_is_quiet_for_us() {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap() };
        let s = Service::new().unwrap();
        let user = s.user().unwrap();
        for h in [Some(Hush::Most), Some(Hush::All), None] {
            s.set(h).unwrap();
            assert_eq!((s.now().unwrap(), s.user().unwrap()), ((h, h.is_some()), user));
        }
        s.lets().unwrap();
    }
}
