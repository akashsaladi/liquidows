//! Two panes on the main screen: says when each has a picture, and how busy this is while nothing happens and while something moves.
use liquidows_control::{Pane, Panes};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow;

fn main() {
    let began = Instant::now();
    let p = Panes::new(unsafe { GetDesktopWindow() }.0 as isize, 1.25, Arc::new(move |id, _| println!("{:5} ms  pane {id} has a picture", began.elapsed().as_millis())));
    let bar = |id, x| Pane { id, x, y: 10, w: 240, h: 46, radius: 23.0 };
    for (what, x) in [("set out", 100), ("moved", 400), ("moved", 700)] {
        println!("{:5} ms  {what}", began.elapsed().as_millis());
        p.set(vec![bar(1, x), bar(2, 1200), Pane { id: 3, x: 600, y: 200, w: 600, h: 700 + x as u32 / 10, radius: 30.0 }]);
        std::thread::sleep(Duration::from_millis(1800));
    }
}
