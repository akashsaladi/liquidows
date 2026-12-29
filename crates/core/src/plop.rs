//! The sound of a drop: it goes into the water, and a smaller one jumps up and falls back. It is worked out when it is needed, so there is no
//! file to carry along.
use std::f32::consts::TAU;

const RATE: f32 = 48_000.0;
const SECS: f32 = 1.0;
/// How loud the loudest moment is, 1 being all there is.
const PEAK: f32 = 0.55;

/// Air under water: a tone that climbs while the hole above it closes, and fades.
#[derive(Clone, Copy)]
struct Bubble {
    at: f32,
    from: f32,
    to: f32,
    rise: f32,
    attack: f32,
    fade: f32,
    loud: f32,
    /// -1 is left, 1 is right.
    side: f32,
}

/// Always the same numbers, so that it always sounds the same.
struct Dice(u32);
impl Dice {
    fn roll(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32
    }
}

fn bubbles() -> Vec<Bubble> {
    let mut all = vec![
        Bubble { at: 0.0, from: 250.0, to: 700.0, rise: 0.070, attack: 0.006, fade: 0.075, loud: 1.0, side: -0.05 },
        Bubble { at: 0.22, from: 620.0, to: 1350.0, rise: 0.040, attack: 0.003, fade: 0.042, loud: 0.50, side: 0.12 },
    ];
    // The water runs back: small ones, close together at first.
    let mut dice = Dice(0x4567_8911);
    for _ in 0..9 {
        let (when, high, bend, loud) = (dice.roll(), dice.roll(), dice.roll(), dice.roll());
        let late = when * when;
        let f = 700.0 * (1800.0f32 / 700.0).powf(high);
        all.push(Bubble {
            at: 0.05 + 0.35 * late,
            from: f,
            to: f * (1.15 + 0.35 * bend),
            rise: 0.02,
            attack: 0.003,
            fade: 0.012 + 9.0 / f,
            loud: 0.10 * (0.3 + 0.7 * loud) * (1.0 - 0.75 * late) * (700.0 / f).sqrt(),
            side: bend * 1.2 - 0.6,
        });
    }
    all
}

/// Left and right, between -1 and 1.
fn samples() -> Vec<[f32; 2]> {
    let n = (SECS * RATE) as usize;
    let mut out = vec![[0.0f32; 2]; n];
    for b in bubbles() {
        let mut turn = 0.0f32;
        for (i, x) in out.iter_mut().skip((b.at * RATE) as usize).take((b.fade * 8.0 * RATE) as usize).enumerate() {
            let t = i as f32 / RATE;
            turn = (turn + (b.from + (b.to - b.from) * (1.0 - (-(t / b.rise).powf(1.5)).exp())) / RATE) % 1.0;
            let v = ((TAU * turn).sin() + 0.14 * (2.0 * TAU * turn).sin()) * b.loud * (1.0 - (-t / b.attack).exp()) * (-t / b.fade).exp();
            x[0] += v * (1.0 - b.side);
            x[1] += v * (1.0 + b.side);
        }
    }
    // A little of the room around it.
    let dry: Vec<f32> = out.iter().map(|x| (x[0] + x[1]) * 0.5).collect();
    for (ms, loud, ear) in [(19.0, 0.20, 0), (27.0, 0.18, 1), (43.0, 0.15, 1), (59.0, 0.12, 0), (83.0, 0.09, 1), (107.0, 0.07, 0), (139.0, 0.05, 1), (167.0, 0.04, 0)] {
        let mut soft = 0.0f32;
        for (x, d) in out.iter_mut().skip((ms * RATE / 1000.0) as usize).zip(&dry) {
            soft += 0.25 * (d - soft);
            x[ear] += 0.9 * loud * soft;
        }
    }
    let top = out.iter().flatten().fold(f32::MIN_POSITIVE, |a, v| a.max(v.abs()));
    for (i, x) in out.iter_mut().enumerate() {
        let end = ((n - i) as f32 / (0.08 * RATE)).min(1.0);
        *x = x.map(|v| v * PEAK / top * end);
    }
    out
}

/// The same as a file that Windows can play: two channels of 16 bits.
pub fn wav() -> Vec<u8> {
    let sound = samples();
    let len = (sound.len() * 4) as u32;
    let mut f = Vec::with_capacity(44 + len as usize);
    f.extend(b"RIFF");
    f.extend((36 + len).to_le_bytes());
    f.extend(b"WAVEfmt ");
    f.extend(16u32.to_le_bytes());
    f.extend([1u16, 2].map(u16::to_le_bytes).concat());
    f.extend([RATE as u32, RATE as u32 * 4].map(u32::to_le_bytes).concat());
    f.extend([4u16, 16].map(u16::to_le_bytes).concat());
    f.extend(b"data");
    f.extend(len.to_le_bytes());
    f.extend(sound.iter().flatten().flat_map(|v| ((v * 32767.0) as i16).to_le_bytes()));
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_a_whole_file() {
        let f = wav();
        let size = |at: usize| u32::from_le_bytes(f[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!((&f[..4], &f[8..16], &f[36..40]), (&b"RIFF"[..], &b"WAVEfmt "[..], &b"data"[..]));
        assert_eq!((size(4), size(40)), (f.len() - 8, f.len() - 44));
        assert_eq!(size(24), 48_000);
        assert!(f.len() < 200_000, "{}", f.len());
    }
    #[test]
    fn it_does_not_crackle() {
        let s = samples();
        let top = s.iter().flatten().fold(0.0f32, |a, v| a.max(v.abs()));
        assert!(top <= PEAK + 0.001 && top > PEAK * 0.9, "{top}");
        assert!(s[0][0].abs() < 0.001 && s[s.len() - 1][0].abs() < 0.001, "it starts and ends in silence");
        let step = s.windows(2).flat_map(|w| [w[1][0] - w[0][0], w[1][1] - w[0][1]]).fold(0.0f32, |a, v| a.max(v.abs()));
        assert!(step < 0.08, "no jumps: {step}");
    }
    #[test]
    fn a_second_drop_follows_the_first() {
        let s = samples();
        let loud = |from: f32, to: f32| s[(from * RATE) as usize..(to * RATE) as usize].iter().map(|x| x[0] * x[0] + x[1] * x[1]).sum::<f32>();
        assert!(loud(0.0, 0.05) > loud(0.22, 0.27) && loud(0.22, 0.27) > loud(0.16, 0.21));
        assert!(loud(0.7, 1.0) < loud(0.0, 0.3) / 1000.0, "and then it is quiet");
    }
}
