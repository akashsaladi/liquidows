//! The control centre in the corner: what it is told, and what a click in it means here.
use crate::app::{App, Tick};
use crate::jobs::Msg;
use crate::overlay::{Overlay, Side};
use crate::state::*;
use liquidows_control as control;
use liquidows_core::config::{Edge, Island};
use liquidows_platform::power::Mode;
use liquidows_platform::{audio, media, net, power, tray, wins};
use std::rc::Rc;

impl App {
    /// Where it opens on that screen.
    pub fn control_place(&self, s: &Overlay) -> control::Place {
        let (m, scale) = (&s.m, s.scale);
        // In the corner next to the bar, wherever that is. The size follows the screen only, not how big the bar is set to be.
        let edge = self.st.cfg.bar.edge;
        let bar = (s.bar_reach(edge) * scale) as i32;
        let mut free = [m.x, m.y, m.x + m.w, m.y + m.h];
        match edge {
            Edge::Bottom => free[3] -= bar,
            Edge::Top | Edge::Setup => free[1] += bar,
            Edge::Left => free[0] += bar,
            Edge::Right => free[2] -= bar,
        }
        let (x, y) = edge.corner();
        // It runs out of the block that was clicked and back into it. A panel that is open there has closed by then.
        // Laying out the whole bar takes a while, and without a panel everything is at rest anyway.
        let rest = |i| if self.shown.panel.is_none() { s.island(i) } else { s.at_rest(&self.st, i) };
        let from = rest(Island::Status).or_else(|| rest(Island::Pill)).map(|r| {
            let px = |v: f32, o: i32| o + (v * scale).round() as i32;
            [px(r.x, m.x), px(r.y, m.y), px(r.right(), m.x), px(r.bottom(), m.y)]
        });
        control::Place { free, left: x == 0.0, low: y == 1.0, scale: m.scale, from }
    }
    /// Somebody may open it there: have the window and the graphics card ready.
    pub fn warm_control(&self, n: usize) {
        if !control::alive() {
            self.feed_control();
        }
        control::warm(self.control_place(&self.screens[n]), self.link.post(Msg::Control));
    }
    /// The button is down on the block, and most likely it will be let go there too.
    pub fn peek_control(&self, n: usize) {
        control::peek(self.control_place(&self.screens[n]), self.link.post(Msg::Control));
    }
    /// Open it on that screen, or close it.
    pub fn control(&mut self, monitor: isize) {
        let Some(s) = self.screen(monitor).or(self.screens.first()) else { return };
        let (place, id) = (self.control_place(s), s.m.id);
        self.st.monitor = id;
        // A panel of ours that is open has taken it from somebody else.
        let front = wins::foreground();
        let before = if self.screens.iter().any(|s| s.input == front) { self.before } else { front };
        let opens = !control::shown();
        if opens {
            self.close(false);
            // A bar that hides comes out for it, so there is a block to come out of. It leaves again once this is closed.
            if self.revealed.is_none() && !self.covered.contains(&id) && self.screen(id).is_some_and(|s| s.side != Side::Here) {
                self.revealed = Some((id, self.st.cfg.bar.edge.both()[0]));
                self.after(Tick::Look, 400);
                self.aside();
            }
            // While its window is there it knows everything already.
            if !control::alive() {
                self.feed_control();
            }
        }
        control::toggle(place, before, self.link.post(Msg::Control));
        if opens {
            // The screen may be another one than last time.
            self.feed_control();
            // What Windows does not announce is asked for each time.
            let _ = self.to.net.send(net::Cmd::Devices);
            let _ = self.to.audio.send(audio::Cmd::Refresh);
            let _ = self.to.power.send(power::Pick::Refresh);
            let _ = self.to.light.send(power::Cmd::Refresh);
        }
    }

    pub fn feed_control(&self) {
        let st = &self.st;
        let song = st.track.as_ref().map(|t| control::Song { title: t.title.clone(), artist: t.artist.clone(), cover: st.cover.as_ref().map(|c| c.0.clone()), playing: t.playing });
        let device = st.net.devices.iter().filter(|d| d.connected).map(|d| d.name.as_str()).collect::<Vec<_>>().join(", ");
        let icons = st.tray.iter().enumerate().filter(|(_, i)| i.available()).filter_map(|(n, i)| Some((n, i.image.clone()?))).collect();
        let battery = st.battery.as_ref().map(|b| {
            let left = b.minutes.map(|m| format!(" · {}", liquidows_core::i18n::span(m as i64 * 60))).unwrap_or_default();
            (crate::views::bar::battery_glyph(b, st.saving()), liquidows_core::i18n::percent(b.percent) + &left)
        });
        control::set(|m| {
            (m.quiet, m.battery) = (st.cfg.alerts.do_not_disturb, battery);
            (m.wifi, m.bluetooth, m.device, m.icons) = (st.net.wifi, st.net.bluetooth, device, icons);
            (m.silent, m.saver) = (st.sound.mic, st.mode.map(|m| m == Mode::Efficiency));
            m.network.clone_from(&st.net.name);
            (m.volume, m.muted) = (st.sound.volume, st.sound.muted);
            m.bright = st.screens.iter().find(|s| s.monitor == st.monitor).map(|s| (s.monitor, s.level));
            m.focus = st.timer.as_ref().is_some_and(|t| t.focus);
            m.song = song;
        });
    }

    pub fn controlled(&mut self, a: control::Act) {
        use control::{Act as C, Foot, Tile};
        let quick = |q| Act::Open(What::Quick(q));
        let url = |u: &str| Act::Url(u.into());
        let act = match a {
            C::Slide(Tile::Volume, v) => return self.slide_to(&Slide::Volume, v),
            C::Slide(_, v) => {
                if let Some(m) = self.st.screens.iter().find(|s| s.monitor == self.st.monitor).map(|s| s.monitor) {
                    self.slide_to(&Slide::Brightness(m), v);
                }
                return;
            }
            C::WifiPower => match self.st.net.wifi {
                Some(on) => Act::Wifi(!on),
                None => url("ms-settings:network"),
            },
            C::Prev => Act::Media(media::Cmd::Prev),
            C::Play => Act::Media(media::Cmd::Toggle),
            C::Next => Act::Media(media::Cmd::Next),
            C::Mute => Act::Mute,
            C::SoundDevice => quick(Quick::Sound),
            C::Devices if self.st.net.bluetooth.is_some() => quick(Quick::Bluetooth),
            C::Devices => url("ms-settings:bluetooth"),
            C::Icon(i) => return self.background(i, tray::Click::Left),
            C::IconMenu(i) => return self.background(i, tray::Click::Right),
            C::Foot(f) => match f {
                Foot::Battery => quick(Quick::Power),
                Foot::Access => url("ms-settings:easeofaccess"),
                Foot::Lock => Act::Session(Session::Lock),
                Foot::Settings => Act::Open(What::Settings(Page::General)),
                // Behind a menu, so that no single click turns the computer off.
                Foot::Power => {
                    let at = self.at_block();
                    return self.act(Act::Open(What::Menu(Menu::Power)), at);
                }
            },
            C::Tile(t) => match t {
                Tile::Wifi if self.st.net.wifi.is_some() => quick(Quick::Wifi),
                Tile::Wifi => url("ms-settings:network"),
                Tile::Bluetooth => match self.st.net.bluetooth {
                    Some(on) => Act::Bluetooth(!on),
                    None => url("ms-settings:bluetooth"),
                },
                Tile::Focus if self.st.timer.as_ref().is_some_and(|t| t.focus) => Act::TimerStop,
                Tile::Focus => Act::Focus,
                // The program that plays, or its window if that is open.
                Tile::Media => match self.st.track.as_ref().and_then(|t| crate::views::home::player_target(&self.st, &t.app)) {
                    Some(a) => a,
                    None => return,
                },
                Tile::Microphone => {
                    let _ = self.to.audio.send(audio::Cmd::ToggleMic);
                    return;
                }
                Tile::Saver => match self.st.mode {
                    Some(m) => Act::Mode(if m == Mode::Efficiency { Mode::Balanced } else { Mode::Efficiency }),
                    None => quick(Quick::Power),
                },
                Tile::Dark => {
                    let dark = self.st.pal.dark;
                    Act::Set(Rc::new(move |c| c.look.flip(dark)))
                }
                Tile::Screenshot => url("ms-screenclip:"),
                Tile::Background => quick(Quick::Tray),
                Tile::Quiet => Act::Set(Rc::new(|c| c.alerts.do_not_disturb ^= true)),
                Tile::Picker => Act::ColorPicker,
                Tile::Night => url("ms-settings:nightlight"),
                Tile::Cast => url("ms-settings-connectabledevices:devicediscovery"),
                Tile::Base | Tile::Brightness | Tile::Volume => return,
            },
            C::Nothing | C::Outside => return,
        };
        let at = crate::acts::At { monitor: self.st.monitor, ..self.keyboard() };
        self.act(act, at);
    }
    /// A click on an icon of the notification area. What the program opens belongs to the block the glass goes back into.
    fn background(&mut self, i: usize, c: tray::Click) {
        let at = self.at_block();
        self.tray_icon(i, at, c);
    }
    fn at_block(&self) -> crate::acts::At {
        let monitor = self.st.monitor;
        let block = self.screen(monitor).and_then(|s| s.island(Island::Status).or_else(|| s.island(Island::Pill))).unwrap_or_default();
        crate::acts::At { monitor, from: block, x: block.cx(), y: block.cy(), ..self.keyboard() }
    }
}
