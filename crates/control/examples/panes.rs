//! Two panes on the main screen, and a pill that runs out of the edge and back: says what is heard of them, and when.
use liquidows_control::{Pane, Panes, Seen};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};
use windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow;

fn main() {
    let began = Instant::now();
    let (tx, rx) = channel();
    let tx = std::sync::Mutex::new(tx);
    let p = Panes::new(
        unsafe { GetDesktopWindow() }.0 as isize,
        1.25,
        std::sync::Arc::new(move |s| {
            let _ = tx.lock().unwrap().send(s);
        }),
    );
    let bar = |id, x| Pane { id, x, y: 10, w: 240, h: 46, radius: 23.0 };
    let hear = |ms: u64| {
        let end = Instant::now() + Duration::from_millis(ms);
        while let Ok(s) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
            println!("{:5} ms  {s:?}", began.elapsed().as_millis());
            if let Seen::Liquid(id, ..) = s {
                p.go(id);
            }
        }
    };
    for (what, x) in [("set out", 100), ("moved", 400), ("moved", 700)] {
        println!("{:5} ms  {what}", began.elapsed().as_millis());
        p.set(vec![bar(1, x), bar(2, 1200), Pane { id: 3, x: 600, y: 200, w: 600, h: 700 + x as u32 / 10, radius: 30.0 }]);
        hear(1200);
    }
    p.set(vec![]);
    let pill = Pane { id: 4, x: 724, y: 10, w: 472, h: 78, radius: 30.0 };
    for back in [false, true, false, true] {
        println!("{:5} ms  pour {}", began.elapsed().as_millis(), if back { "back" } else { "out" });
        p.pour(pill, back, false, 1.0);
        p.set(if back { vec![] } else { vec![pill] });
        hear(1800);
    }
}
