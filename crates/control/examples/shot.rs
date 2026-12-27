//! `shot BEHIND.raw OUT.bmp SCALE [SECONDS] [press]`: the control centre with made-up values, so long after it was opened.
use liquidows_platform::image::Pixels;
use std::sync::Arc;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let px = (0..128 * 128).flat_map(|i| if (((i % 128) as f32 - 64.0).hypot((i / 128) as f32 - 64.0) / 9.0) as i32 & 1 == 0 { [48, 40, 226, 255] } else { [70, 150, 250, 255] }).collect();
    let song = Some(liquidows_control::Song { title: "Evening".into(), artist: "The Long Name Orchestra".into(), cover: Some(Arc::new(Pixels { w: 128, h: 128, bgra: px })), playing: false });
    // `icons=N`: so many programs in the background.
    let n: usize = a.iter().find_map(|x| x.strip_prefix("icons=")).map_or(6, |n| n.parse().unwrap());
    let icon = |i: usize| {
        let c = [[60, 180, 90, 255], [220, 120, 40, 255], [70, 90, 235, 255], [200, 70, 170, 255]][i % 4];
        let round = |k: usize| ((k % 32) as f32 - 15.5).hypot((k / 32) as f32 - 15.5) < 15.0;
        Arc::new(Pixels { w: 32, h: 32, bgra: (0..32 * 32).flat_map(|k| if round(k) { c } else { [0; 4] }).collect() })
    };
    let icons = (0..n).map(|i| (i, icon(i))).collect();
    let m = liquidows_control::Model {
        wifi: Some(true),
        network: "Home".into(),
        bluetooth: Some(true),
        device: "Headphones".into(),
        icons,
        battery: Some(('\u{E858}', "78% · 5h 12m".into())),
        saver: Some(true),
        silent: Some(false),
        song,
        bright: Some((1, 0.588)),
        volume: 0.82,
        ..Default::default()
    };
    // `from=x,y,w,h`: the block it comes out of, in pixels.
    let scale: f32 = a[2].parse().unwrap();
    let from = a.iter().find_map(|x| x.strip_prefix("from=")).map(|s| s.split(',').map(|n| n.parse::<f32>().unwrap() / scale).collect::<Vec<_>>());
    let from = from.map(|f| liquidows_control::Source { x: f[0] + f[2] / 2.0, y: f[1] + f[3] / 2.0, hw: f[2] / 2.0, hh: f[3] / 2.0 });
    let mut j = liquidows_control::Jelly::new(false, from.unwrap_or_default());
    let mut run = |secs: f32| (0..(secs * 120.0) as u32).for_each(|_| j.step(1.0 / 120.0));
    run(a.get(3).and_then(|s| s.parse().ok()).unwrap_or(4.0));
    if a.iter().any(|x| x == "press") {
        // Pulled to the right.
        j.touch(Some(4), Some((230.0, 300.0)));
        (0..60).for_each(|_| j.step(1.0 / 120.0));
    }
    liquidows_control::shot(&a[0], &a[1], scale, &m, &j).unwrap();
}
