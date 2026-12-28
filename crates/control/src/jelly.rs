//! What makes the glass behave like drops: tiles run out of one point and melt apart, swell under the
//! finger, stretch after it and wobble when it lets go. Springs only; no Windows in here.
use crate::model::{ROOM, TILES, WIDE};

/// How far two surfaces reach for each other while they part.
const MELT: f32 = 34.0;

#[derive(Clone, Copy, Default, Debug)]
pub struct Bob {
    pub x: f32,
    v: f32,
    pub to: f32,
}
impl Bob {
    pub fn at(x: f32) -> Bob {
        Bob { x, v: 0.0, to: x }
    }
    pub fn step(&mut self, dt: f32, omega: f32, zeta: f32) {
        self.v += (omega * omega * (self.to - self.x) - 2.0 * zeta * omega * self.v) * dt;
        self.x += self.v * dt;
    }
    pub fn speed(&self) -> f32 {
        self.v
    }
    pub fn still(&self) -> bool {
        (self.x - self.to).abs() < 0.002 && self.v.abs() < 0.02
    }
    pub fn rest(&mut self) {
        (self.x, self.v) = (self.to, 0.0);
    }
}

#[derive(Clone, Copy, Default)]
struct Drop {
    /// From the point it comes out of to its place.
    out: Bob,
    late: f32,
    swell: Bob,
    pull: [Bob; 2],
}
/// How a tile looks right now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub cx: f32,
    pub cy: f32,
    pub hw: f32,
    pub hh: f32,
    pub radius: f32,
    /// How much of its words is to be seen.
    pub words: f32,
}
pub struct Jelly {
    drops: [Drop; TILES.len()],
    light: Bob,
    finger: (f32, f32),
    /// Animations are switched off in Windows.
    calm: bool,
    source: Source,
    /// On the way back into it.
    back: bool,
}
/// What the drops run out of and back into: a middle and half a size, in units, measured from the corner of the panel.
/// It may well lie outside of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Source {
    pub x: f32,
    pub y: f32,
    pub hw: f32,
    pub hh: f32,
}
impl Default for Source {
    /// A small drop in the upper right corner.
    fn default() -> Source {
        Source { x: WIDE - ROOM - 40.0, y: ROOM + 10.0, hw: 20.0, hh: 14.0 }
    }
}

impl Jelly {
    pub fn new(calm: bool, source: Source) -> Jelly {
        let mut j = Jelly { drops: Default::default(), light: Bob::at(0.0), finger: (0.0, 0.0), calm, source, back: false };
        let far = TILES.map(|(_, r, _)| (r.x + ROOM + r.w / 2.0 - source.x).hypot(r.y + ROOM + r.h / 2.0 - source.y));
        let (near, most) = far.iter().fold((f32::MAX, 1.0f32), |(a, b), f| (a.min(*f), b.max(*f)));
        // The nearest set out first, the last of them a moment later.
        for (d, f) in j.drops.iter_mut().zip(far) {
            *d = Drop { out: Bob { x: if calm { 1.0 } else { 0.0 }, v: 0.0, to: 1.0 }, late: if calm { 0.0 } else { (f - near) / most * 0.08 }, ..Default::default() };
        }
        j
    }
    /// Turn round: back into where they came from, or out again.
    pub fn turn(&mut self, back: bool) {
        self.back = back;
        self.touch(None, None);
        for d in &mut self.drops {
            d.out.to = !back as u8 as f32;
            d.late = 0.0;
        }
    }
    /// All of them are back in there.
    pub fn gone(&self) -> bool {
        self.back && self.drops.iter().all(|d| d.out.x < 0.02)
    }
    /// The finger holds this tile here, or nothing.
    pub fn touch(&mut self, tile: Option<usize>, at: Option<(f32, f32)>) {
        self.light.to = if tile.is_some() { 1.0 } else { 0.0 };
        if let Some(p) = at {
            self.finger = p;
        }
        for (i, d) in self.drops.iter_mut().enumerate() {
            let held = tile == Some(i);
            d.swell.to = held as u8 as f32;
            let r = TILES[i].1;
            let c = (r.x + ROOM + r.w / 2.0, r.y + ROOM + r.h / 2.0);
            // The further away, the less every bit more pulls.
            let pull = |n: f32| if held { 9.0 * (n / 90.0).tanh() } else { 0.0 };
            d.pull[0].to = pull(self.finger.0 - c.0);
            d.pull[1].to = pull(self.finger.1 - c.1);
        }
        if self.calm {
            self.drops.iter_mut().for_each(|d| {
                d.pull = Default::default();
                d.swell = Default::default();
            });
            self.light.rest();
        }
    }
    pub fn step(&mut self, dt: f32) {
        // Small steps, or a stiff spring runs away after a pause.
        let n = (dt.clamp(0.0, 0.05) / 0.004).ceil().max(1.0);
        let h = dt.clamp(0.0, 0.05) / n;
        for _ in 0..n as u32 {
            self.light.step(h, 16.0, 1.0);
            for d in &mut self.drops {
                if d.late > 0.0 {
                    d.late -= h;
                } else {
                    // Out with a swing, back without one: it must not shoot past the block.
                    let (omega, zeta) = if self.back { (24.0, 1.0) } else { (18.0, 0.74) };
                    d.out.step(h, omega, zeta);
                }
                d.swell.step(h, 25.0, 0.38);
                d.pull[0].step(h, 23.0, 0.34);
                d.pull[1].step(h, 27.0, 0.34);
            }
        }
        if self.still() {
            self.light.rest();
            for d in &mut self.drops {
                d.out.rest();
                d.swell.rest();
                d.pull.iter_mut().for_each(Bob::rest);
            }
        }
    }
    pub fn still(&self) -> bool {
        self.light.still() && self.drops.iter().all(|d| d.late <= 0.0 && d.out.still() && d.swell.still() && d.pull.iter().all(Bob::still))
    }
    /// Still on the way from the block to their places.
    pub fn arriving(&self) -> bool {
        self.drops.iter().any(|d| d.late > 0.0 || !d.out.still())
    }
    /// Where the finger is, how strong its light is, how far the drops reach for each other.
    pub fn light(&self) -> [f32; 4] {
        let out = |f: fn(f32, f32) -> f32, from: f32| self.drops.iter().map(|d| d.out.x.clamp(0.0, 1.0)).fold(from, f);
        // While all of them lie on the block they are nothing but the block, and have its size.
        let left = (out(f32::max, 0.0) / 0.12).min(1.0);
        [self.finger.0, self.finger.1, self.light.x.clamp(0.0, 1.2), MELT * left * (1.0 - out(f32::min, 1.0)).sqrt()]
    }
    /// All the drops cover, with their light and shadow, and where a held one may swell to: left, top, right, bottom.
    pub fn bounds(&self) -> [f32; 4] {
        (0..TILES.len()).map(|i| self.look(i)).fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, l| {
            let m = MELT * 0.5 + 24.0;
            [b[0].min(l.cx - l.hw - m), b[1].min(l.cy - l.hh - m), b[2].max(l.cx + l.hw + m), b[3].max(l.cy + l.hh + m)]
        })
    }
    pub fn look(&self, i: usize) -> Look {
        let (d, (_, r, radius)) = (&self.drops[i], TILES[i]);
        let (cx, cy) = (r.x + ROOM + r.w / 2.0, r.y + ROOM + r.h / 2.0);
        let (o, s) = (d.out.x, self.source);
        // In the beginning all of them together have the shape of what they come out of.
        let grown = |from: f32, to: f32| from * (1.0 - o) + to * o;
        let (px, py) = (d.pull[0].x, d.pull[1].x);
        // What it gains along the pull it loses across, so it seems to keep its volume.
        let (sx, sy) = (px.abs() * 0.55, py.abs() * 0.55);
        let (hw, hh) = ((grown(s.hw, r.w / 2.0) + d.swell.x * 4.5 + sx - sy * 0.6).max(1.0), (grown(s.hh, r.h / 2.0) + d.swell.x * 4.5 + sy - sx * 0.6).max(1.0));
        // Half circles stay half circles, whatever the size.
        let radius = if radius * 2.0 >= r.w.min(r.h) - 0.5 { hw.min(hh) } else { grown(s.hw.min(s.hh), radius).max(0.0).min(hw).min(hh) };
        Look { cx: grown(s.x, cx) + px * 0.5, cy: grown(s.y, cy) + py * 0.5, hw, hh, radius, words: ((o - 0.72) / (1.0 - 0.72)).clamp(0.0, 1.0) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Tile;

    fn run(j: &mut Jelly, secs: f32) -> f32 {
        let mut t = 0.0;
        while t < secs && !j.still() {
            j.step(1.0 / 60.0);
            t += 1.0 / 60.0;
        }
        t
    }
    fn at_rest(j: &Jelly) {
        for (i, (_, r, radius)) in TILES.iter().enumerate() {
            let l = j.look(i);
            assert_eq!((l.cx, l.cy, l.hw, l.hh, l.words), (r.x + ROOM + r.w / 2.0, r.y + ROOM + r.h / 2.0, r.w / 2.0, r.h / 2.0, 1.0));
            assert!((l.radius - radius).abs() < 0.01);
        }
        assert_eq!(j.light()[3], 0.0, "nothing melts together at rest");
    }
    #[test]
    fn drops_run_to_their_places_and_come_to_rest() {
        let mut j = Jelly::new(false, Source::default());
        assert!(!j.still() && j.light()[3] == 0.0, "at first it is the block and nothing else");
        run(&mut j, 0.1);
        assert!(j.light()[3] > 25.0);
        assert!(run(&mut j, 3.0) < 1.5);
        at_rest(&j);
    }
    #[test]
    fn it_comes_out_of_the_block_and_goes_back_into_it() {
        let block = Source { x: -140.0, y: -30.0, hw: 95.0, hh: 24.0 };
        let mut j = Jelly::new(false, block);
        let is_block = |j: &Jelly| {
            for i in 0..TILES.len() {
                let l = j.look(i);
                assert!((l.cx - block.x).abs() < 15.0 && (l.cy - block.y).abs() < 15.0 && (l.hw - block.hw).abs() < 5.0 && (l.hh - block.hh).abs() < 5.0, "{l:?}");
                assert_eq!(l.words, 0.0);
            }
        };
        is_block(&j);
        run(&mut j, 3.0);
        at_rest(&j);
        j.turn(true);
        let mut t = 0.0;
        while !j.gone() {
            j.step(1.0 / 60.0);
            assert!(j.drops.iter().all(|d| d.out.x > -0.01), "nothing shoots past it");
            t += 1.0 / 60.0;
        }
        assert!(t < 0.35, "{t}");
        is_block(&j);
        // Somebody changed their mind.
        j.turn(false);
        assert!(!j.gone());
        run(&mut j, 3.0);
        at_rest(&j);
    }
    #[test]
    fn a_touch_swells_and_wobbles_back() {
        let mut j = Jelly::new(false, Source::default());
        run(&mut j, 3.0);
        // Two round ones next to each other.
        let of = |t| TILES.iter().position(|x| x.0 == t).unwrap();
        let (one, other) = (of(Tile::Microphone), of(Tile::Saver));
        let r = TILES[one].1;
        j.touch(Some(one), Some((r.x + ROOM + 60.0, r.y + ROOM + 50.0)));
        run(&mut j, 3.0);
        assert!(j.look(one).hw > 46.0 && j.look(other).hw == 46.0);
        j.touch(None, None);
        let mut least = f32::MAX;
        for _ in 0..60 {
            j.step(1.0 / 60.0);
            least = least.min(j.look(one).hh);
        }
        assert!(least < 45.5, "it swings through: {least}");
        run(&mut j, 3.0);
        at_rest(&j);
    }
    #[test]
    fn a_long_pause_does_no_harm() {
        let mut j = Jelly::new(false, Source::default());
        for _ in 0..200 {
            j.step(5.0);
        }
        at_rest(&j);
    }
    #[test]
    fn without_animations_it_is_simply_there() {
        let mut j = Jelly::new(true, Source::default());
        j.touch(Some(1), Some((0.0, 0.0)));
        j.step(0.1);
        assert!(j.still());
        at_rest(&j);
    }
}
