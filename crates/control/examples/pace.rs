//! `pace L T R B TOP BOTTOM [ROUNDS]`: opens and closes the control centre for real and says how evenly its pictures came.
//! The first four are the block it comes out of, in pixels.
use liquidows_control as control;
use std::sync::Arc;
use std::time::Duration;

fn main() {
    unsafe { windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).unwrap() };
    let a: Vec<i32> = std::env::args().skip(1).map(|s| s.parse().unwrap()).collect();
    let place = control::Place { free: [0, a[4], 1920, a[5]], left: false, low: a[1] > a[5] / 2, scale: 1.25, from: Some([a[0], a[1], a[2], a[3]]) };
    let say = |what: &str| {
        let mut v = std::mem::take(&mut *control::PACE.lock().unwrap());
        if v.len() < 2 {
            return println!("{what}: nothing");
        }
        v.remove(0);
        let (mut gap, mut work): (Vec<f32>, Vec<f32>) = v.iter().copied().unzip();
        let late = gap.iter().filter(|g| **g > 20.0).count();
        gap.sort_by(f32::total_cmp);
        work.sort_by(f32::total_cmp);
        let at = |v: &[f32], p: f32| v[((v.len() - 1) as f32 * p) as usize];
        println!(
            "{what}: {:3} pictures, {late:2} late, gap median {:5.1} 95% {:5.1} worst {:5.1} ms, work median {:5.1} worst {:5.1} ms",
            gap.len(),
            at(&gap, 0.5),
            at(&gap, 0.95),
            at(&gap, 1.0),
            at(&work, 0.5),
            at(&work, 1.0)
        );
    };
    for _ in 0..a.get(6).copied().unwrap_or(5) {
        control::toggle(place, 0, Arc::new(|_| {}));
        std::thread::sleep(Duration::from_millis(1600));
        say("open ");
        control::close();
        std::thread::sleep(Duration::from_millis(1100));
        say("close");
    }
}
