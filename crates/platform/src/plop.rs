//! The sound of the pill coming out.
use windows::core::PCWSTR;
use windows::Win32::Media::Audio::*;

/// Play it, without waiting for it. It counts as a sound of the system, so its volume is that of *System sounds* in Windows.
pub fn play() {
    let _ = std::thread::Builder::new().name("plop".into()).spawn(|| {
        let sound = liquidows_core::plop::wav();
        // It stays until it has been played, and then its memory is free again.
        unsafe { _ = PlaySoundW(PCWSTR(sound.as_ptr().cast()), None, SND_MEMORY | SND_SYNC | SND_NODEFAULT | SND_SYSTEM) };
    });
}
