//! Everything at a glance: one sheet with what runs in the background and how the computer is doing. A click on a part opens it.
use super::bar::{percent, speed};
use crate::state::*;
use crate::ui::*;
use liquidows_core::color::{Color, Palette};
use liquidows_core::config::Island;
use liquidows_core::i18n::tr;
use liquidows_core::{rect, Rect};

const W: f32 = 372.0;
const PAD: f32 = 14.0;
const GAP: f32 = 10.0;
const ROUND: f32 = 22.0;
const ICONS: f32 = 52.0;
const TALL: f32 = 208.0;
const NET: f32 = 74.0;
/// The room for one icon.
const CELL: f32 = 40.0;

fn icons(st: &State) -> Vec<usize> {
    st.tray.iter().enumerate().filter(|(_, i)| i.available()).map(|(i, _)| i).collect()
}
pub fn size(st: &State) -> (f32, f32) {
    let top = if icons(st).is_empty() { 0.0 } else { ICONS + GAP };
    (W, PAD * 2.0 + top + TALL + GAP + NET)
}

/// How it is, in a word.
fn memory_word(v: f32) -> &'static str {
    match v {
        v if v > 0.92 => tr("Nearly full"),
        v if v > 0.8 => tr("Filling up"),
        _ => tr("Fine"),
    }
}
fn cpu_word(v: f32) -> &'static str {
    match v {
        v if v > 0.85 => tr("Flat out"),
        v if v > 0.5 => tr("Busy"),
        _ => tr("Calm"),
    }
}
/// What is full turns amber, then red.
fn fill(c: &Palette, v: f32) -> Color {
    if v > 0.8 {
        super::bar::load_color(c, v)
    } else {
        c.text
    }
}
/// As large as it fits: in some languages these words are long.
fn fitting(ui: &Ui, s: &str, size: f32, room: f32) -> f32 {
    size * ((room - 1.0) / ui.p.measure(s, size, 600).max(1.0)).min(1.0)
}
/// How many of `n` stand for this share. As long as there is anything, at least one.
fn lit(v: f32, n: usize) -> usize {
    let v = v.clamp(0.0, 1.0);
    ((v * n as f32).round() as usize).clamp((v > 0.0) as usize, n)
}

pub fn draw(ui: &mut Ui) {
    let st = ui.st;
    let mut a = ui.p.area().inset(PAD, PAD);
    let all = icons(st);
    if !all.is_empty() {
        row(ui, a.cut_top(ICONS), &all);
        a.cut_top(GAP);
    }
    let mut two = a.cut_top(TALL);
    a.cut_top(GAP);
    let left = two.cut_left((two.w - GAP) / 2.0);
    two.cut_left(GAP);
    memory(ui, left);
    processor(ui, two.cut_top((TALL - GAP) / 2.0));
    two.cut_top(GAP);
    disk(ui, two);
    network(ui, a.cut_top(NET));
}

/// A part of the sheet that opens what it is about.
fn tile(ui: &mut Ui, r: Rect, name: &str, now: String, i: Island) {
    ui.glass(r, ROUND, ui.c.card);
    ui.spot(r, name, ROUND, Act::Open(What::Widget(i))).detail = now;
}

fn row(ui: &mut Ui, r: Rect, all: &[usize]) {
    ui.glass(r, r.h / 2.0, ui.c.card);
    let places = ((r.w - 12.0) / CELL) as usize;
    let shown = if all.len() > places { places - 1 } else { all.len() };
    let more = all.len() - shown;
    let wide = (shown + (more > 0) as usize) as f32 * CELL;
    let mut a = r.center(wide, CELL);
    for &i in &all[..shown] {
        super::quick::tray_icon(ui, i, a.cut_left(CELL));
    }
    if more > 0 {
        let q = a.cut_left(CELL);
        ui.center(&format!("+{more}"), q, 12.5, 600, ui.c.dim);
        ui.spot(q, tr("In the background"), 11.0, Act::Open(What::Quick(Quick::Tray)));
    }
}

fn memory(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let s = &st.stats;
    let of = |n: u64| n as f32 / s.mem_total.max(1) as f32;
    let v = of(s.mem_used);
    let sum = tr("{} of {}").replacen("{}", &bytes(s.mem_used), 1).replacen("{}", &bytes(s.mem_total), 1);
    tile(ui, r, tr("Memory"), format!("{}, {sum}", percent(v)), Island::Memory);
    let most = st.top.first();
    let (x, y) = (r.cx(), r.y + 82.0);
    const N: usize = 28;
    let (on, top) = (lit(v, N), most.map_or(0, |p| lit(of(p.memory), N)));
    for i in 0..N {
        let (sin, cos) = ((i as f32 + 0.5) / N as f32 * std::f32::consts::TAU).sin_cos();
        let at = |q: f32| (x + q * sin, y - q * cos);
        // First what the largest program has, then the rest.
        let col = match i {
            i if i >= on => c.track,
            i if i < top => c.accent,
            _ => fill(&c, v).alpha(0.82),
        };
        ui.p.line(at(56.0), at(66.0), 4.0, col);
    }
    let word = memory_word(v);
    ui.center(word, rect(x - 50.0, y - 22.0, 100.0, 24.0), fitting(ui, word, 17.0, 100.0), 600, c.text);
    ui.center(&percent(v), rect(x - 48.0, y + 2.0, 96.0, 18.0), 12.5, 400, c.dim);
    let mut low = rect(r.x + 14.0, r.bottom() - 42.0, r.w - 28.0, 30.0);
    match most {
        Some(p) => {
            ui.picture(&IconRef::App(p.exe.clone()), low.cut_left(20.0).center(20.0, 20.0));
            low.cut_left(8.0);
            let size = bytes(p.memory);
            let w = ui.p.measure(&size, 12.5, 600) + 4.0;
            ui.right(&size, low.cut_right(w), 12.5, 600, c.text);
            ui.text(&st.app_name(&p.exe), low, 12.5, 400, c.text);
        }
        None => ui.center(&sum, low, 12.5, 400, c.dim),
    }
}

fn processor(ui: &mut Ui, r: Rect) {
    let c = ui.c;
    let v = ui.st.stats.cpu;
    tile(ui, r, tr("Processor"), percent(v), Island::Cpu);
    let a = r.inset(15.0, 12.0);
    let word = cpu_word(v);
    ui.text(word, rect(a.x, a.y, a.w, 26.0), fitting(ui, word, 19.0, a.w), 600, c.text);
    ui.text(&format!("{} {}", percent(v), tr("in use")), rect(a.x, a.y + 27.0, a.w, 17.0), 12.5, 400, c.dim);
    const N: usize = 26;
    let (on, step) = (lit(v, N), (a.w - 3.0) / (N - 1) as f32);
    for i in 0..N {
        let x = a.x + 1.5 + i as f32 * step;
        ui.p.line((x, a.bottom() - 10.0), (x, a.bottom() - 2.0), 2.6, if i < on { fill(&c, v) } else { c.track });
    }
}

fn disk(ui: &mut Ui, r: Rect) {
    let c = ui.c;
    let d = ui.st.stats.disks.first().cloned().unwrap_or_default();
    let used = if d.total > 0 { 1.0 - d.free as f32 / d.total as f32 } else { 0.0 };
    tile(ui, r, tr("Disks"), tr("{} free").replace("{}", &bytes(d.free)), Island::Disk);
    let a = r.inset(15.0, 12.0);
    let free = bytes(d.free);
    let w = ui.p.measure(&free, 19.0, 600) + 6.0;
    ui.text(&free, rect(a.x, a.y, w, 26.0), 19.0, 600, c.text);
    ui.text(tr("free"), rect(a.x + w, a.y + 4.0, a.w - w, 20.0), 12.5, 400, c.dim);
    const ACROSS: usize = 18;
    const DOWN: usize = 4;
    let on = lit(used, ACROSS * DOWN);
    let (dx, dy) = ((a.w - 4.0) / (ACROSS - 1) as f32, 8.6);
    for i in 0..ACROSS * DOWN {
        let (x, y) = (a.x + 2.0 + (i % ACROSS) as f32 * dx, a.bottom() - 2.0 - (DOWN - 1 - i / ACROSS) as f32 * dy);
        ui.p.circle(x, y, 2.0, if i < on { fill(&c, used) } else { c.track });
    }
}

fn network(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let name = if st.net.name.is_empty() { tr("Not connected") } else { &st.net.name };
    let now = format!("↓ {}   ↑ {}", speed(st.stats.down), speed(st.stats.up));
    tile(ui, r, tr("Network"), format!("{name}, {now}"), Island::Network);
    let mut a = r.inset(15.0, 12.0);
    let words = a.cut_left(a.w * 0.52);
    ui.text(name, rect(words.x, words.y, words.w, 26.0), 17.0, 600, c.text);
    ui.text(&now, rect(words.x, words.y + 28.0, words.w, 18.0), 12.0, 400, c.dim);
    a.cut_left(12.0);
    // What came goes up from the line, what was sent goes down.
    const N: usize = 26;
    let last: Vec<(f32, f32)> = st.traffic.iter().rev().take(N).copied().collect();
    let peak = last.iter().flat_map(|t| [t.0, t.1]).fold(64.0 * 1024.0, f32::max);
    let step = (a.w - 3.0) / (N - 1) as f32;
    for i in 0..N {
        let x = a.right() - 1.5 - i as f32 * step;
        let (down, up) = last.get(i).copied().unwrap_or_default();
        let (top, low) = (a.cy() - 2.5, a.cy() + 3.5);
        ui.p.line((x, top), (x, top - 0.1 - down / peak * (a.h / 2.0 - 5.0)), 2.4, if down > 0.0 { c.text } else { c.track });
        ui.p.line((x, low), (x, low + 0.1 + up / peak * (a.h / 2.0 - 6.0)), 2.4, if up > 0.0 { c.accent.alpha(0.75) } else { c.track });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_little_is_not_nothing() {
        assert_eq!([lit(0.0, 20), lit(0.001, 20), lit(0.5, 20), lit(1.0, 20), lit(7.0, 20), lit(f32::MIN, 20)], [0, 1, 10, 20, 20, 0]);
    }
}
