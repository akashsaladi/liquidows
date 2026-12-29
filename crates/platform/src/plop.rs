//! The sound of the pill coming out.
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Media::Audio::*;

/// Play it, without waiting for it. It counts as a sound of the system, so its volume is that of *System sounds* in Windows.
pub fn play() {
    let _ = std::thread::Builder::new().name("plop".into()).spawn(|| {
        // It stays until it has been played, and then its memory is free again.
        once(&liquidows_core::plop::wav());
    });
}
fn once(sound: &[u8]) {
    unsafe { _ = PlaySoundW(PCWSTR(sound.as_ptr().cast()), None, SND_MEMORY | SND_SYNC | SND_NODEFAULT | SND_SYSTEM) };
}

/// For which call it rings; 0 for none.
static RINGING: AtomicU32 = AtomicU32::new(0);
/// Somebody is calling: two drops and a pause, until it is told to stop, or nobody can still be waiting.
pub fn ring(call: Option<u32>) {
    let mine = call.unwrap_or(0);
    if RINGING.swap(mine, SeqCst) == mine || mine == 0 {
        return;
    }
    let _ = std::thread::Builder::new().name("ring".into()).spawn(move || {
        let (sound, since) = (liquidows_core::plop::wav(), Instant::now());
        let goes_on = || RINGING.load(SeqCst) == mine && since.elapsed() < Duration::from_secs(90);
        while goes_on() {
            for _ in 0..2 {
                if goes_on() {
                    once(&sound);
                }
            }
            for _ in 0..12 {
                if goes_on() {
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
    });
}
