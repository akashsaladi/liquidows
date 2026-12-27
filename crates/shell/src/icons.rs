//! Where pictures come from. A key is an app id, a path, or one of these prefixes.
use liquidows_core::kept::{Icons, Kept};
use liquidows_platform::image::Pixels;
use liquidows_platform::{apps, image, util, wins};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

/// Pixels of an app icon; depends on how fine the screens are.
pub static SIZE: AtomicI32 = AtomicI32::new(64);

/// Pictures that came with notifications.
pub const FACE: &str = "face:";

/// Pictures to look at closely: only a few of them are kept.
pub const BIG: &str = "big:";

/// What was fetched before, also by an earlier run.
static KEPT: Mutex<Option<Icons>> = Mutex::new(None);
/// After so many days an icon is fetched again, in case the program has a new one.
const FRESH: u32 = 7;

fn kept() -> MutexGuard<'static, Option<Icons>> {
    KEPT.lock().unwrap_or_else(|e| e.into_inner())
}
fn today() -> u32 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| (d.as_secs() / 86_400) as u32)
}
pub fn open_kept(path: &std::path::Path) {
    *kept() = Icons::open(path, today()).ok();
}
/// At once, if it was fetched before.
pub fn recall(key: &str) -> Option<Pixels> {
    kept().as_mut()?.get(key, SIZE.load(Relaxed) as u32).map(|k| Pixels { w: k.w, h: k.h, bgra: k.bgra })
}
/// The icon of an app, straight from Windows, and kept for the next time.
fn fetch(key: &str, idle: bool) -> Option<Pixels> {
    let px = SIZE.load(Relaxed);
    let ask = || apps::icon(key, px).or_else(|| apps::sender_icon(key));
    // Not for longer than that: whoever waits for the file would have to wait for an idle moment too.
    let p = if idle { util::in_background(ask) } else { ask() }?;
    // Documents have the icon of their kind; there may be any number of them.
    let is = |e: &str| key.to_lowercase().ends_with(e);
    let document = (key.contains(":\\") || key.starts_with("\\\\")) && !is(".exe") && !is(".lnk");
    // Without an icon in the program this is the blank one of Windows. Its window may have a better one later.
    let blank = is(".exe") && !apps::has_icon(key);
    if let Some(i) = kept().as_mut().filter(|_| !document && !blank) {
        let _ = i.put(key, px as u32, &Kept { w: p.w, h: p.h, bgra: p.bgra.clone(), day: today() });
    }
    Some(p)
}
/// Fetch the icons of all apps before anybody asks, one by one and only while the computer has nothing better to do.
/// `changed` are those of programs that are not what they were; `tell` hears about icons that are new.
pub fn ahead(mut keys: Vec<String>, changed: Vec<String>, tell: impl Fn(String, Pixels) + Send + 'static) {
    static BUSY: AtomicBool = AtomicBool::new(false);
    static CHANGED: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let news = || CHANGED.lock().unwrap_or_else(|e| e.into_inner());
    news().extend(changed);
    // Programs that are not in the list of apps have one too.
    let old = kept().as_ref().map(|i| i.older(today().saturating_sub(FRESH - 1))).unwrap_or_default();
    keys.extend(old);
    if BUSY.swap(true, Relaxed) {
        return;
    }
    util::thread("icons ahead", move || {
        {
            for k in keys {
                let px = SIZE.load(Relaxed) as u32;
                let day = kept().as_ref().and_then(|i| i.day(&k, px));
                let new = news().contains(&k);
                if day.is_some_and(|d| today().saturating_sub(d) < FRESH) && !new {
                    continue;
                }
                news().retain(|c| *c != k);
                let old = day.and_then(|_| recall(&k));
                let now = fetch(&k, true);
                if let (Some(old), Some(now)) = (old, now) {
                    if old.bgra != now.bgra {
                        tell(k, now);
                    }
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        BUSY.store(false, Relaxed);
    });
}

/// Slow; runs on a worker thread. `window` is one of the app's, if it has any.
pub fn load(key: &str, window: Option<isize>) -> Option<Pixels> {
    if let Some(p) = key.strip_prefix("preview:") {
        return apps::preview(p, 256);
    }
    if let Some(p) = key.strip_prefix(BIG) {
        return image::load(p, crate::jobs::BIG).ok().or_else(|| apps::preview(p, 256));
    }
    if let Some(p) = key.strip_prefix("wall:") {
        return image::load(p, 280).ok();
    }
    if let Some(p) = key.strip_prefix(FACE) {
        return image::load(p, 128).ok();
    }
    if key.starts_with("tray:") || key.is_empty() {
        return None;
    }
    let ext = std::path::Path::new(key).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    // An icon chosen by the user.
    if key.contains(":\\") && ["png", "jpg", "jpeg", "ico", "webp", "bmp"].contains(&ext.as_str()) {
        return image::load(key, 96).ok();
    }
    // Without an icon in the program Windows would only give a blank one.
    let own = window.filter(|_| ext == "exe" && !apps::has_icon(key)).and_then(wins::icon);
    own.or_else(|| fetch(key, false))
}
