//! Notifications that other apps show.
use crate::sqlite::Db;
use crate::Post;
use liquidows_core::looks::Looks;
use liquidows_core::toast::{buttons, face, kind, launch, lines, link, Button, Face, Kind};
use std::collections::HashSet;
use std::ffi::CStr;
use std::fs::File;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};
use windows::core::*;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::UI::Notifications::Management::*;
use windows::UI::Notifications::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Note {
    pub id: u32,
    pub app: String,
    pub aumid: String,
    pub title: String,
    pub body: String,
    /// Seconds since 1970, UTC.
    pub at: i64,
    pub face: Option<Face>,
    /// Where a click leads, when the notification says so itself.
    pub link: Option<String>,
    /// What it tells its own program when it is clicked: which chat, which page.
    pub launch: Option<String>,
    pub kind: Kind,
    /// To take a call or to turn it down, if its program can be told. Other notifications keep theirs to themselves.
    pub buttons: Vec<Button>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Windows does not let us read them.
    Denied,
    /// Everything there is, and which of it is new.
    All(Vec<Note>, Vec<u32>),
}
#[derive(Clone, Copy, Debug)]
pub enum Cmd {
    Look,
    Remove(u32),
    Clear,
}

/// The list that Windows itself keeps.
fn database() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Microsoft\Windows\Notifications\wpndatabase.db"))
}
type Stamp = (u64, SystemTime);
/// Changes whenever a notification comes or goes, and costs next to nothing to ask for. The time in the
/// folder lags behind, only an open file tells the real one.
fn stamp() -> Option<(Stamp, Option<Stamp>)> {
    let of = |p: PathBuf| {
        let m = File::open(p).ok()?.metadata().ok()?;
        Some((m.len(), m.modified().ok()?))
    };
    let db = database()?;
    // New entries go to a second file first, which is not always there.
    Some((of(db.clone())?, of(db.with_extension("db-wal"))))
}

const SETTINGS: &str = r"Software\Microsoft\Windows\CurrentVersion\Notifications";
/// Senders that Windows shows whatever else it keeps to itself.
fn always(sender: &str) -> bool {
    static ALL: OnceLock<Vec<String>> = OnceLock::new();
    let all = ALL.get_or_init(|| crate::util::reg_texts(HKEY_LOCAL_MACHINE, &format!(r"{SETTINGS}\QuietHours\AlwaysAllowedApps")));
    sender == "Windows.ActionCenter.UrgentNotification" || all.iter().any(|a| a == sender)
}
/// What the user has set for one sender.
fn set(sender: &str, name: &str) -> Option<u32> {
    crate::util::reg_u32(HKEY_CURRENT_USER, &format!(r"{SETTINGS}\Settings\{sender}"), name)
}
pub(crate) fn has_banner(sender: &str) -> bool {
    set(sender, "ShowBanner") != Some(0)
}
/// Senders whose notifications Windows shows but does not keep. Nobody hears of those, so while Windows is quiet they are nowhere.
pub fn unkept() -> Vec<String> {
    let mut all = crate::util::reg_keys(HKEY_CURRENT_USER, &format!(r"{SETTINGS}\Settings"));
    all.retain(|s| set(s, "ShowInActionCenter") == Some(0) && set(s, "Enabled") != Some(0) && has_banner(s) && !always(s));
    all
}
/// What sort it is, and with that whether Windows shows it by itself.
fn sort(xml: &str, tag: &str, sender: &str) -> Kind {
    match kind(xml, tag, || set(sender, "AllowUrgentNotifications") == Some(1)) {
        Kind::Call => Kind::Call,
        // Without a banner of its own there is only the pill.
        k if (k != Kind::Plain || always(sender)) && !has_banner(sender) => Kind::Plain,
        _ if always(sender) => Kind::Alarm,
        k => k,
    }
}

/// The buttons of a call that do something when they are pressed here.
fn answers(xml: &str, sender: &str) -> Vec<Button> {
    let mut all = buttons(xml);
    if all.iter().any(|b| !b.link) && !crate::activate::listens(sender) {
        all.retain(|b| b.link);
    }
    all
}

/// Read them from the list that Windows itself keeps. The official way to the words of a notification brings
/// some builds of Windows 11 down, along with whoever asked, as soon as there are three of them. It also leaves
/// out the pictures. `None` when the list cannot be read or looks different than expected. `known` are those
/// from the last time.
fn read(ids: &[u32], known: &[Note]) -> Option<Vec<Note>> {
    const ONE: &CStr = c"SELECT n.Payload, h.PrimaryId, n.ArrivalTime FROM Notification n JOIN NotificationHandler h ON h.RecordId = n.HandlerId WHERE n.Id = ?1 ORDER BY n.ArrivalTime DESC LIMIT 1";
    // What a program calls it. Asked for by itself, as it is not worth losing the rest for.
    const TAG: &CStr = c"SELECT Tag FROM Notification WHERE Id = ?1 ORDER BY ArrivalTime DESC LIMIT 1";
    let db = Db::open(&database()?)?;
    let mut out = vec![];
    for id in ids {
        let Some([xml, sender, at]) = db.rows(ONE, *id as i64)?.pop().and_then(|r| <[String; 3]>::try_from(r).ok()) else { continue };
        let mut lines = lines(&xml);
        let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
        let tag = db.rows(TAG, *id as i64).and_then(|mut r| r.pop()?.pop()).unwrap_or_default();
        let kind = sort(&xml, &tag, &sender);
        let buttons = if kind == Kind::Call { answers(&xml, &sender) } else { vec![] };
        out.push(Note {
            id: *id,
            app: known.iter().find(|n| n.aumid == sender).map_or_else(|| crate::apps::sender_name(&sender), |n| n.app.clone()),
            aumid: sender,
            title,
            body: lines.join("\n"),
            at: at.parse::<i64>().unwrap_or(0) / 10_000_000 - 11_644_473_600,
            face: face(&xml),
            link: link(&xml),
            launch: launch(&xml),
            kind,
            buttons,
        });
    }
    Some(out)
}
/// The official way, in case the other one stops working.
fn ask(n: &UserNotification) -> Result<Note> {
    // Windows does not say who sent it when the program was not installed as a package.
    let info = n.AppInfo().ok();
    let mut lines = vec![];
    for b in n.Notification()?.Visual()?.Bindings()? {
        for t in b.GetTextElements()? {
            let t = t.Text()?.to_string();
            if !t.trim().is_empty() {
                lines.push(t.trim().to_string());
            }
        }
    }
    let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
    Ok(Note {
        id: n.Id()?,
        app: info.as_ref().and_then(|i| i.DisplayInfo().ok()?.DisplayName().ok()).map(|s| s.to_string()).unwrap_or_default(),
        aumid: info.and_then(|i| i.AppUserModelId().ok()).map(|s| s.to_string()).unwrap_or_default(),
        title,
        body: lines.join("\n"),
        at: n.CreationTime()?.UniversalTime / 10_000_000 - 11_644_473_600,
        ..Default::default()
    })
}

/// Removing or clearing a notification through the listener does not always take: Windows keeps handing
/// the same ones back, so they would reappear. We remember the ids the user got rid of and leave them out
/// until Windows drops them for good. `present` are the ids it lists now; `cleared` means the user just
/// cleared everything.
fn still_gone(gone: &mut HashSet<u32>, present: &[u32], cleared: bool) {
    if cleared {
        gone.extend(present.iter().copied());
    }
    // Once Windows forgets one, so do we, so a later notification may reuse its id.
    gone.retain(|id| present.contains(id));
}

/// So often one that is not written down yet is looked for again: some seven seconds.
const LATE: u32 = 28;
/// So often in a row Windows may fail to answer before somebody else has to show them.
const DEAF: u32 = 5;
/// Counts the turns of whoever listens, to see that they are still there.
static TURNS: AtomicU32 = AtomicU32::new(0);
pub fn turns() -> u32 {
    TURNS.load(Relaxed)
}

pub fn start(post: Post<Event>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    crate::util::thread("notifications", move || {
        // Whoever counts on hearing of them has to know when that is over.
        if std::panic::catch_unwind(AssertUnwindSafe(|| listen(rx, &post))).is_err() {
            post(Event::Denied);
        }
    });
    tx
}
fn listen(rx: Receiver<Cmd>, post: &Post<Event>) {
    let Ok(mut l) = UserNotificationListener::Current() else { return post(Event::Denied) };
    let allowed = |s: Result<UserNotificationListenerAccessStatus>| s.is_ok_and(|s| s == UserNotificationListenerAccessStatus::Allowed);
    if !allowed(l.GetAccessStatus()) && !allowed(l.RequestAccessAsync().and_then(|a| a.join())) {
        post(Event::Denied);
    }
    let mut last: Vec<Note> = vec![];
    // Whoever keeps Windows quiet has to know that we can hear, even when there is nothing yet.
    let (mut told, mut deaf) = (false, 0);
    // What there was at the last look, words or not.
    let (mut looked, mut late): (Vec<u32>, u32) = (vec![], 0);
    let mut seen: Option<HashSet<u32>> = None;
    // The ones the user removed or cleared, kept out until Windows stops listing them.
    let mut gone: HashSet<u32> = HashSet::new();
    // Still to be done, if the look right after it fails.
    let (mut cleared, mut forced) = (false, false);
    let mut looks = Looks::default();
    loop {
        TURNS.fetch_add(1, Relaxed);
        // The change event only works for packaged apps, so look every now and then. Every notification
        // there is costs several calls into another process, so ask first whether anything was written.
        // Nobody waits long for the words of one that has come.
        match rx.recv_timeout(Duration::from_millis(if late > 0 { 250 } else { 700 })) {
            Ok(Cmd::Remove(id)) => {
                let _ = l.RemoveNotification(id);
                gone.insert(id);
                forced = true;
                looks.again();
            }
            Ok(Cmd::Clear) => {
                let _ = l.ClearNotifications();
                (cleared, forced) = (true, true);
                looks.again();
            }
            Ok(Cmd::Look) => looks.again(),
            Err(RecvTimeoutError::Timeout) => {}
            Err(_) => break,
        }
        // Before the look: what is written during it counts for the next one.
        if !looks.due(stamp()) {
            continue;
        }
        let access = l.GetAccessStatus();
        if !allowed(access.clone()) {
            if std::mem::take(&mut told) {
                post(Event::Denied);
            }
            // What comes while the user has forbidden it is shown by Windows, and no news afterwards.
            if access.is_ok() {
                seen = None;
            }
            looks.again();
            continue;
        }
        let Ok(list) = l.GetNotificationsAsync(NotificationKinds::Toast).and_then(|a| a.join()) else {
            // The service behind it may have started again, and knows nothing of this one.
            deaf += 1;
            if deaf >= DEAF {
                if std::mem::take(&mut told) {
                    post(Event::Denied);
                }
                l = UserNotificationListener::Current().unwrap_or(l);
            }
            looks.again();
            continue;
        };
        deaf = 0;
        let ids: Vec<u32> = (&list).into_iter().filter_map(|n| n.Id().ok()).collect();
        still_gone(&mut gone, &ids, cleared);
        cleared = false;
        if !forced && told && seen.is_some() && ids.len() == looked.len() && ids.iter().all(|i| looked.contains(i)) {
            continue;
        }
        let mut now = match read(&ids, &last) {
            Some(v) => v,
            None if late < LATE => {
                late += 1;
                looks.again();
                continue;
            }
            None => list.into_iter().filter_map(|n| ask(&n).ok()).collect(),
        };
        // One that is not written down yet is there the next time. If it never is, only a change makes us ask again.
        late = if now.len() < ids.len() && late < LATE { late + 1 } else { 0 };
        looked = if late == 0 {
            now.iter().map(|n| n.id).collect()
        } else {
            looks.again();
            vec![]
        };
        forced = false;
        now.retain(|n| !n.title.is_empty() || !n.body.is_empty());
        // Leave out the ones the user got rid of, so a closed panel stays cleared.
        now.retain(|n| !gone.contains(&n.id));
        now.sort_by_key(|n| std::cmp::Reverse(n.at));
        let ids: HashSet<u32> = now.iter().map(|n| n.id).collect();
        // What was there before we started is not news.
        let new = seen.as_ref().map_or(vec![], |s| ids.difference(s).copied().collect());
        seen = Some(ids);
        if now != last || !told {
            told = true;
            last = now.clone();
            post(Event::All(now, new));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleared_notifications_stay_gone_until_windows_drops_them() {
        let mut gone = HashSet::new();
        // The user clears while 1, 2 and 3 are listed: all are remembered.
        still_gone(&mut gone, &[1, 2, 3], true);
        assert_eq!(gone, HashSet::from([1, 2, 3]));
        // Windows keeps handing the same ones back: still left out, so the reopened panel is empty.
        still_gone(&mut gone, &[3, 2, 1], false);
        assert_eq!(gone, HashSet::from([1, 2, 3]));
        // Windows finally drops 2: forgotten, the other two stay out.
        still_gone(&mut gone, &[1, 3], false);
        assert_eq!(gone, HashSet::from([1, 3]));
        // A genuinely new notification is not held back.
        still_gone(&mut gone, &[1, 3, 4], false);
        assert!(!gone.contains(&4));
        // Once they all leave, nothing is remembered and an id may be reused.
        still_gone(&mut gone, &[], false);
        assert!(gone.is_empty());
    }

    #[test]
    fn one_removed_notification_does_not_come_back() {
        // The user dismissed 7 while 7 and 8 were listed.
        let mut gone = HashSet::from([7]);
        still_gone(&mut gone, &[7, 8], false);
        assert!(gone.contains(&7), "held back while Windows still lists it");
        still_gone(&mut gone, &[8], false);
        assert!(gone.is_empty(), "forgotten once Windows drops it");
    }
}
