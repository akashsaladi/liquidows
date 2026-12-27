//! What the control centre shows and what a click on it means. No Windows in here, so it can be tested.
//!
//! All lengths are in units of which there are `UNIT` to a point at 100 %.
use liquidows_platform::image::Pixels;
use std::sync::Arc;

pub const UNIT: f32 = 0.7;
/// Room around the tiles for their shadows.
pub const ROOM: f32 = 30.0;
pub const WIDE: f32 = 422.0 + ROOM * 2.0;
pub const HIGH: f32 = 826.0 + ROOM * 2.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tile {
    Wifi,
    Media,
    Bluetooth,
    Focus,
    /// What other programs keep in the notification area.
    Background,
    Brightness,
    Volume,
    Dark,
    Microphone,
    Saver,
    Screenshot,
    Quiet,
    Picker,
    Night,
    Cast,
    /// Battery, accessibility, lock, settings and power in one row.
    Base,
}
/// The parts of the lowest tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Foot {
    Battery,
    Access,
    Lock,
    Settings,
    Power,
}
use Tile::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Rect {
    pub fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

/// Where the tiles are and how round, measured from the corner of the first one.
pub const TILES: [(Tile, Rect, f32); 16] = {
    const fn t(k: Tile, x: f32, y: f32, w: f32, h: f32, r: f32) -> (Tile, Rect, f32) {
        (k, Rect { x, y, w, h }, r)
    }
    [
        t(Wifi, 0.0, 0.0, 202.0, 92.0, 46.0),
        t(Media, 220.0, 0.0, 202.0, 202.0, 48.0),
        t(Bluetooth, 0.0, 110.0, 202.0, 92.0, 46.0),
        t(Focus, 0.0, 220.0, 202.0, 92.0, 46.0),
        t(Background, 220.0, 220.0, 202.0, 92.0, 46.0),
        t(Brightness, 0.0, 330.0, 422.0, 92.0, 38.0),
        t(Volume, 0.0, 440.0, 422.0, 92.0, 38.0),
        t(Quiet, 0.0, 550.0, 92.0, 92.0, 46.0),
        t(Dark, 110.0, 550.0, 92.0, 92.0, 46.0),
        t(Microphone, 220.0, 550.0, 92.0, 92.0, 46.0),
        t(Saver, 330.0, 550.0, 92.0, 92.0, 46.0),
        t(Screenshot, 0.0, 660.0, 92.0, 92.0, 46.0),
        t(Picker, 110.0, 660.0, 92.0, 92.0, 46.0),
        t(Night, 220.0, 660.0, 92.0, 92.0, 46.0),
        t(Cast, 330.0, 660.0, 92.0, 92.0, 46.0),
        t(Base, 0.0, 770.0, 422.0, 56.0, 28.0),
    ]
};
/// Where the sliders run: from, and how long.
pub const BRIGHT_BAR: (f32, f32) = (51.0, 318.0);
pub const VOLUME_BAR: (f32, f32) = (51.0, 266.0);
/// Icons side by side on the tile for the background: how many, the middle of the first, from one to the next.
pub const SLOTS: usize = 4;
pub const SLOT: (f32, f32) = (44.0, 38.0);
/// The buttons on the lowest tile and their middles.
pub const FEET: [(Foot, f32); 4] = [(Foot::Access, 238.0), (Foot::Lock, 288.0), (Foot::Settings, 338.0), (Foot::Power, 388.0)];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    WifiPower,
    /// The Bluetooth devices there are.
    Devices,
    /// An icon of the notification area, and the menu it has.
    Icon(usize),
    IconMenu(usize),
    Foot(Foot),
    Prev,
    Play,
    Next,
    /// Slide to a value from 0 to 1.
    Slide(Tile, f32),
    Mute,
    SoundDevice,
    Tile(Tile),
    /// A place on a tile where nothing happens.
    Nothing,
    Outside,
}

#[derive(Default)]
pub struct Song {
    pub title: String,
    pub artist: String,
    pub cover: Option<Arc<Pixels>>,
    pub playing: bool,
}

#[derive(Default)]
pub struct Model {
    pub wifi: Option<bool>,
    pub network: String,
    pub bluetooth: Option<bool>,
    /// What is connected.
    pub device: String,
    /// The icons of the notification area, each with its number there.
    pub icons: Vec<(usize, Arc<Pixels>)>,
    /// Whether the microphone is switched off, and whether power is saved.
    pub silent: Option<bool>,
    pub saver: Option<bool>,
    /// No notifications for now.
    pub quiet: bool,
    /// The sign for the battery and what there is to say about it.
    pub battery: Option<(char, String)>,
    pub song: Option<Song>,
    /// The screen it belongs to, and how bright that is.
    pub bright: Option<(isize, f32)>,
    pub volume: f32,
    pub muted: bool,
    /// A timer for concentrating is running.
    pub focus: bool,
    pub pressed: Option<Tile>,
    /// Where the pointer is while it holds something, in the window.
    pub finger: Option<(f32, f32)>,
}

impl Model {
    /// How white a tile is: what is switched on shines.
    pub fn lit(&self, t: Tile) -> bool {
        match t {
            Microphone => self.silent == Some(true),
            Saver => self.saver == Some(true),
            Quiet => self.quiet,
            _ => false,
        }
    }
    /// So many icons have a place of their own. With more of them the last place says how many there are besides.
    pub fn placed(&self) -> usize {
        if self.icons.len() > SLOTS {
            SLOTS - 1
        } else {
            self.icons.len()
        }
    }
    /// Takes a point of the window.
    pub fn hit(&self, x: f32, y: f32) -> Act {
        let (x, y) = (x - ROOM, y - ROOM);
        let Some((t, r, _)) = TILES.iter().find(|t| t.1.has(x, y)) else { return Act::Outside };
        let (x, y) = (x - r.x, y - r.y);
        match t {
            Wifi if (x - 45.0).hypot(y - 46.0) < 30.0 => Act::WifiPower,
            Media if y > 138.0 => match x {
                ..72.0 => Act::Prev,
                72.0..130.0 => Act::Play,
                _ => Act::Next,
            },
            Media if self.song.is_some() => Act::Tile(*t),
            Media => Act::Nothing,
            Bluetooth if (x - 45.0).hypot(y - 46.0) >= 30.0 => Act::Devices,
            Background if y < 56.0 => match self.icons.get(((x - SLOT.0) / SLOT.1 + 0.5).floor().max(-1.0) as isize as usize) {
                Some(i) if ((x - SLOT.0) / SLOT.1).round() < self.placed() as f32 => Act::Icon(i.0),
                _ => Act::Tile(*t),
            },
            Brightness if y > 38.0 && self.bright.is_some() => Act::Slide(*t, slid(BRIGHT_BAR, x)),
            Volume if y > 38.0 && x < 46.0 => Act::Mute,
            Volume if y > 38.0 && x > 362.0 => Act::SoundDevice,
            Volume if y > 38.0 => Act::Slide(*t, slid(VOLUME_BAR, x)),
            Brightness | Volume => Act::Nothing,
            Tile::Base => match FEET.iter().find(|f| (x - f.1).abs() < 25.0) {
                Some(f) => Act::Foot(f.0),
                None if x < 200.0 => Act::Foot(Foot::Battery),
                None => Act::Nothing,
            },
            _ => Act::Tile(*t),
        }
    }
    /// A slider that is held follows the pointer anywhere.
    pub fn drag(t: Tile, x: f32) -> f32 {
        slid(if t == Volume { VOLUME_BAR } else { BRIGHT_BAR }, x - ROOM)
    }
}
pub fn tile_at(x: f32, y: f32) -> Option<Tile> {
    TILES.iter().find(|t| t.1.has(x - ROOM, y - ROOM)).map(|t| t.0)
}
fn slid((from, long): (f32, f32), x: f32) -> f32 {
    ((x - from) / long).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(m: &Model, x: f32, y: f32) -> Act {
        m.hit(x + ROOM, y + ROOM)
    }
    #[test]
    fn tiles_do_not_overlap_and_fit() {
        for (i, a) in TILES.iter().enumerate() {
            let r = a.1;
            assert!(r.x >= 0.0 && r.x + r.w <= 422.0 && r.y + r.h <= 826.0);
            assert!(a.2 * 2.0 <= r.w.min(r.h), "{:?} is rounder than it is big", a.0);
            for b in &TILES[i + 1..] {
                let s = b.1;
                assert!(r.x + r.w <= s.x || s.x + s.w <= r.x || r.y + r.h <= s.y || s.y + s.h <= r.y, "{:?} {:?}", a.0, b.0);
            }
        }
    }
    #[test]
    fn the_round_part_switches_and_the_rest_opens() {
        let m = Model::default();
        assert_eq!(at(&m, 45.0, 46.0), Act::WifiPower);
        assert_eq!(at(&m, 150.0, 46.0), Act::Tile(Wifi));
        assert_eq!(at(&m, 100.0, 46.0 + 55.0), Act::Outside);
        assert_eq!((at(&m, 45.0, 156.0), at(&m, 150.0, 156.0)), (Act::Tile(Bluetooth), Act::Devices));
    }
    #[test]
    fn buttons_of_the_player() {
        let m = Model::default();
        assert_eq!([263.0, 322.0, 377.0].map(|x| at(&m, x, 163.0)), [Act::Prev, Act::Play, Act::Next]);
        assert_eq!(at(&m, 300.0, 40.0), Act::Nothing);
        let m = Model { song: Some(Song::default()), ..m };
        assert_eq!(at(&m, 300.0, 40.0), Act::Tile(Media), "to the program that plays");
    }
    #[test]
    fn icons_in_the_background() {
        let dot = Arc::new(Pixels { w: 1, h: 1, bgra: vec![255; 4] });
        let with = |n: usize| Model { icons: (0..n).map(|i| (i * 2, dot.clone())).collect(), ..Default::default() };
        let row = |m: &Model| [264.0, 302.0, 340.0, 378.0].map(|x| at(m, x, 256.0));
        let all = Act::Tile(Background);
        assert_eq!(row(&with(0)), [all; 4]);
        assert_eq!(row(&with(2)), [Act::Icon(0), Act::Icon(2), all, all]);
        assert_eq!(row(&with(4)), [Act::Icon(0), Act::Icon(2), Act::Icon(4), Act::Icon(6)]);
        assert_eq!(row(&with(9)), [Act::Icon(0), Act::Icon(2), Act::Icon(4), all], "the last place says how many more there are");
        assert_eq!((at(&with(4), 222.0, 256.0), at(&with(4), 300.0, 290.0)), (all, all));
    }
    #[test]
    fn the_lowest_tile_has_parts() {
        let m = Model::default();
        assert_eq!([60.0, 238.0, 288.0, 338.0, 388.0].map(|x| at(&m, x, 798.0)), [Foot::Battery, Foot::Access, Foot::Lock, Foot::Settings, Foot::Power].map(Act::Foot));
        assert_eq!(at(&m, 208.0, 798.0), Act::Nothing);
    }
    #[test]
    fn sliders_reach_both_ends() {
        let mut m = Model::default();
        assert_eq!(at(&m, 200.0, 390.0), Act::Nothing, "no screen that can be changed");
        m.bright = Some((1, 0.5));
        assert_eq!(at(&m, 51.0, 390.0), Act::Slide(Brightness, 0.0));
        assert_eq!(at(&m, 51.0 + 159.0, 390.0), Act::Slide(Brightness, 0.5));
        assert_eq!(at(&m, 317.0, 500.0), Act::Slide(Volume, 1.0));
        assert_eq!(Model::drag(Volume, -500.0), 0.0);
        assert_eq!(Model::drag(Brightness, 5000.0), 1.0);
        assert_eq!(at(&m, 30.0, 500.0), Act::Mute);
        assert_eq!(at(&m, 384.0, 500.0), Act::SoundDevice);
    }
}
