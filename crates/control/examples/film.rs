//! `film BEHIND.raw OUT.raw back|out SECONDS…`: a pill on its way out of the camera, or back into it, at these moments.
use liquidows_control::{film, Pane};

fn main() {
    unsafe { windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).unwrap() };
    let a: Vec<String> = std::env::args().skip(1).collect();
    let at: Vec<f32> = a[3..].iter().map(|s| s.parse().unwrap()).collect();
    let pane = Pane { id: 1, x: 960 - 236, y: 10, w: 472, h: 78, radius: 30.0 };
    film(&a[0], &a[1], pane, a[2] == "back", 1.25, &at).unwrap();
}
