//! How a pill comes out of the camera above the screen and goes back into it: a drop swells at the edge, hangs down on a
//! neck, lets go and opens. Springs only; no Windows in here. Points, measured from where it comes out.
use crate::jelly::Bob;

/// How far two surfaces reach for each other.
pub const MELT: f32 = 24.0;
/// How far the pill is open when there is room for its words.
const WORDS: f32 = 0.80;
/// What lies next to its ends, such as a button, keeps this far from them.
const ENDS: f32 = 12.0;
/// Half of the drop that hangs from the edge, before it opens.
const DROP: f32 = 20.0;
/// Half of what holds it there.
const HOLD: f32 = 15.0;

/// A rounded box: its middle, half its size and its radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blob {
    pub x: f32,
    pub y: f32,
    pub hw: f32,
    pub hh: f32,
    pub radius: f32,
}

#[derive(Clone, Debug)]
pub struct Pour {
    /// What it becomes.
    to: Blob,
    /// 0 is out of sight behind the edge, 1 the place of the pill.
    down: Bob,
    /// 0 is a drop, 1 the pill. Each side opens at its own pace, which makes it wobble.
    wide: Bob,
    tall: Bob,
    /// What it hangs on.
    hold: Bob,
    back: bool,
    time: f32,
}

impl Pour {
    pub fn new(to: Blob, back: bool) -> Pour {
        let at = back as u8 as f32;
        Pour { to, down: Bob::at(at), wide: Bob::at(at), tall: Bob::at(at), hold: Bob::at(0.0), back, time: 0.0 }
    }
    /// The pill got another size or place meanwhile.
    pub fn aim(&mut self, to: Blob) {
        self.to = to;
    }
    /// Turn round on the way.
    pub fn turn(&mut self, back: bool) {
        if self.back != back {
            (self.back, self.time) = (back, 0.0);
        }
    }
    pub fn back(&self) -> bool {
        self.back
    }
    pub fn step(&mut self, dt: f32) {
        let n = (dt.clamp(0.0, 0.05) / 0.004).ceil().max(1.0);
        let h = dt.clamp(0.0, 0.05) / n;
        for _ in 0..n as u32 {
            self.time += h;
            if self.back {
                // It closes to a drop, the edge reaches out for it and takes it in.
                (self.wide.to, self.tall.to) = (0.0, 0.0);
                self.wide.step(h, 19.0, 1.0);
                self.tall.step(h, 13.0, 1.0);
                let small = self.wide.x < 0.16;
                self.hold.to = if small && self.down.x > 0.25 { 1.0 } else { 0.0 };
                self.hold.step(h, if small { 26.0 } else { 20.0 }, 1.0);
                self.down.to = if self.wide.x < 0.05 { 0.0 } else { 1.0 };
                self.down.step(h, 14.0, 1.0);
            } else {
                // First the edge swells, then the drop sinks out of it, and once it has let go it opens.
                self.hold.to = if self.down.x < 0.86 { 1.0 } else { 0.0 };
                self.hold.step(h, if self.hold.to > 0.0 { 24.0 } else { 20.0 }, 1.0);
                if self.time > 0.10 || self.down.x > 0.02 {
                    self.down.to = 1.0;
                    self.down.step(h, 11.5, 0.62);
                }
                if self.down.x > 0.97 || self.wide.x > 0.0 {
                    (self.wide.to, self.tall.to) = (1.0, 1.0);
                    self.wide.step(h, 14.0, 0.70);
                    self.tall.step(h, 17.0, 0.58);
                }
            }
        }
        if self.done() {
            [&mut self.down, &mut self.wide, &mut self.tall, &mut self.hold].into_iter().for_each(Bob::rest);
        }
    }
    /// The words may be seen.
    pub fn open(&self) -> bool {
        // The wider the pill gets, the more of it is still missing.
        !self.back && self.wide.x > WORDS && self.to.hw - self.look()[0].hw < ENDS
    }
    pub fn done(&self) -> bool {
        if self.back {
            return self.down.x < 0.03 && self.hold.x < 0.06 && self.wide.x < 0.2;
        }
        self.wide.to == 1.0 && [&self.down, &self.wide, &self.tall].iter().all(|b| b.still()) && self.hold.x < 0.02
    }
    /// The drop, or the pill it has become, and what holds it at the edge. That one is nothing without a size.
    pub fn look(&self) -> [Blob; 2] {
        let (to, drop) = (self.to, DROP.min(self.to.hh));
        let grown = |a: f32, b: f32, t: f32| a + (b - a) * t;
        // The faster it falls the longer it gets, and the slimmer.
        let pull = (self.down.speed() * 1.1).clamp(-5.0, 6.0) * (1.0 - self.wide.x.clamp(0.0, 1.0));
        // Small as long as it is behind the edge.
        let size = grown(0.55, 1.0, self.down.x.clamp(0.0, 1.0));
        let hw = (grown(drop * size, to.hw, self.wide.x) - pull * 0.45).max(3.0);
        let hh = (grown(drop * size, to.hh, self.tall.x) + pull).max(3.0);
        let radius = grown(hw.min(hh), to.radius, self.wide.x.clamp(0.0, 1.0)).min(hw).min(hh);
        // Hanging it goes lower than the pill will, or there would be no neck to see.
        let low = to.y.max(drop + 24.0);
        let rest = grown(low, to.y, self.wide.x.clamp(0.0, 1.0));
        let y = grown(-drop * 1.1, rest, self.down.x);
        let hold = HOLD * self.hold.x.max(0.0);
        [Blob { x: to.x, y, hw, hh, radius }, Blob { x: to.x, y: -HOLD * 0.62, hw: hold, hh: hold, radius: hold }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const PILL: Blob = Blob { x: 0.0, y: 39.0, hw: 190.0, hh: 31.0, radius: 31.0 };
    fn run(p: &mut Pour, mut each: impl FnMut(&Pour)) -> f32 {
        let mut t = 0.0;
        while !p.done() && t < 5.0 {
            p.step(1.0 / 60.0);
            t += 1.0 / 60.0;
            each(p);
        }
        t
    }
    #[test]
    fn it_starts_out_of_sight_and_ends_as_the_pill() {
        let mut p = Pour::new(PILL, false);
        let [d, h] = p.look();
        assert!(d.y + d.hh <= 0.5 && h.hw == 0.0, "{d:?} {h:?}");
        let mut widest = 0.0f32;
        let t = run(&mut p, |p| widest = widest.max(p.look()[0].hw));
        assert!((0.5..1.4).contains(&t), "{t}");
        assert_eq!(p.look()[0], PILL);
        assert_eq!(p.look()[1].hw, 0.0);
        assert!(widest > PILL.hw + 2.0 && widest < PILL.hw * 1.12, "it swings a little: {widest}");
    }
    #[test]
    fn it_hangs_as_a_drop_before_it_opens() {
        let mut p = Pour::new(PILL, false);
        let (mut hung, mut let_go) = (false, false);
        run(&mut p, |p| {
            let [d, h] = p.look();
            // Held at the edge, small, and all of it on the screen.
            hung |= h.hw > 8.0 && d.hw < 24.0 && d.y - d.hh > 0.0 && d.hh > d.hw;
            let_go |= h.hw < 1.0 && d.hw > 26.0;
            assert!(!p.open() || h.hw < HOLD, "no words on a drop");
        });
        assert!(hung && let_go);
    }
    #[test]
    fn its_words_stay_within_it() {
        for hw in [60.0, 140.0, 202.0, 300.0] {
            let to = Blob { hw, ..PILL };
            let (mut p, mut opened) = (Pour::new(to, false), false);
            run(&mut p, |p| {
                opened |= p.open();
                assert!(!opened || p.look()[0].hw > hw - ENDS, "{hw}: {:?}", p.look()[0]);
            });
            assert!(opened);
        }
    }
    #[test]
    fn it_goes_back_into_the_edge() {
        let mut p = Pour::new(PILL, true);
        assert_eq!(p.look()[0], PILL);
        let mut held = false;
        let t = run(&mut p, |p| {
            held |= p.look()[1].hw > 8.0;
            assert!(!p.open() && p.look()[0].hw < PILL.hw + 0.01);
        });
        assert!((0.3..1.1).contains(&t), "{t}");
        let [d, _] = p.look();
        assert!(held && d.y + d.hh < 2.0, "{d:?}");
    }
    #[test]
    fn it_can_turn_round_anywhere() {
        for steps in 0..60 {
            let mut p = Pour::new(PILL, false);
            (0..steps).for_each(|_| p.step(1.0 / 60.0));
            let before = p.look()[0];
            p.turn(true);
            assert_eq!(p.look()[0], before, "nothing jumps");
            assert!(run(&mut p, |_| {}) < 1.5);
            p.turn(false);
            assert!(run(&mut p, |_| {}) < 1.8);
            assert_eq!(p.look()[0], PILL);
        }
    }
    #[test]
    fn it_follows_a_pill_that_changes() {
        let mut p = Pour::new(PILL, false);
        (0..20).for_each(|_| p.step(1.0 / 60.0));
        let other = Blob { hw: 90.0, ..PILL };
        p.aim(other);
        run(&mut p, |_| {});
        assert_eq!(p.look()[0], other);
    }
}
